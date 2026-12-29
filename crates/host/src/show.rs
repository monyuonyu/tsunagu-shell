//! 見せている間のやり取り（送る速さ・操作・途切れたとき）
use super::*;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};

/// 読む糸と、送る輪が分け合う物
struct Talk {
    /// 線が生きているか
    on: AtomicBool,
    /// 相手が最後に描いた絵の番号と、その時刻
    ack: AtomicU32,
    drawn: Mutex<Option<(u32, Instant)>>,
    /// 相手に届いた絵の番号と時刻（まだ数えていない分）
    got: Mutex<Vec<(u32, Instant)>>,
    /// 頼まれた画質・相手にできること（CAN_…）・前に頼らない絵がほしい
    quality: AtomicU8,
    can: AtomicU8,
    fresh: AtomicBool,
    /// 操作の数（来たら、休むのをやめる）
    acts: AtomicU32,
    /// 何か押している間、相手が送ってくる合図の時刻
    beat: Mutex<Option<Instant>>,
}
impl Talk {
    fn alive(&self) -> bool {
        self.on.load(SeqCst)
    }
}
type Hands = Arc<Mutex<ui::Hand>>;

/// 押している間の合図が 4 秒途切れたら、線が切れたと分かる前でも離す
fn let_go(t: &Talk, hand: &Hands) {
    while t.alive() {
        std::thread::sleep(Duration::from_millis(250));
        let late = t
            .beat
            .lock()
            .unwrap()
            .take_if(|b| b.elapsed() > Duration::from_secs(4));
        if late.is_some() {
            hand.lock().unwrap().apply(&[0x1d, 0], In::Free)
        }
    }
}
/// 相手から来る物を読む。終わると手と机が片づき、押したままのキーとボタンが離れる
fn listen(mut r: TcpStream, mut rx: core::proto::Rx, t: &Talk, hand: Hands, desk: ui::Desk) {
    while let Some(m) = read(&mut r, &mut rx, CLIP + 64) {
        let Some(i) = parse(&m) else { continue };
        match i {
            In::Clip(_)
            | In::Want(_)
            | In::Names
            | In::Begin(..)
            | In::Data(_)
            | In::End
            | In::EndPic
            | In::Fetch(..) => desk.ask(&m, i),
            In::Ack(n) => {
                let now = Instant::now();
                if t.can.load(SeqCst) & CAN_GOT == 0 {
                    t.got.lock().unwrap().push((n, now))
                }
                t.ack.store(n, SeqCst);
                // 同じ番号は「生きている」の合図。描くのに時間がかかったとは数えない
                let mut d = t.drawn.lock().unwrap();
                if d.is_none_or(|x| x.0 != n) {
                    *d = Some((n, now))
                }
            }
            In::Got(n) => t.got.lock().unwrap().push((n, Instant::now())),
            In::Quality(v) => t.quality.store(v, SeqCst),
            In::Can(v) => t.can.store(v, SeqCst),
            In::Key0 => t.fresh.store(true, SeqCst),
            In::Beat => *t.beat.lock().unwrap() = Some(Instant::now()),
            i => {
                hand.lock().unwrap().apply(&m, i);
                t.acts.fetch_add(1, SeqCst);
            }
        }
    }
    drop(desk);
    drop(hand);
    t.on.store(false, SeqCst);
    let _ = r.shutdown(Shutdown::Both);
}
/// 送る側。絵のほかに、矢印・音・クリップボードの返事（said）も、待たせずに送る
struct Sender {
    s: TcpStream,
    tx: core::proto::Tx,
    said: Receiver<Vec<u8>>,
}
impl Sender {
    fn put(&mut self, m: &[u8]) -> bool {
        write(&mut self.s, &mut self.tx, m).is_some()
    }
    fn flush(&mut self) -> bool {
        while let Ok(m) = self.said.try_recv() {
            if !self.put(&m) {
                return false;
            }
        }
        true
    }
    /// t だけ待つ。その間に来た返事は、すぐ送る
    fn pass(&mut self, t: Duration) -> bool {
        match self.said.recv_timeout(t) {
            Ok(m) => self.put(&m) && self.flush(),
            Err(RecvTimeoutError::Timeout) => true,
            Err(_) => {
                std::thread::sleep(t);
                true
            }
        }
    }
}
/// 相手が描き終えるのを待つ（溜め込むと、操作への返事が遅れる）。20 秒来なければ、線が切れたとみなす
fn wait_drawn(o: &mut Sender, t: &Talk, pace: &mut Pace, seq: u32, smart: bool) -> bool {
    let since = Instant::now();
    loop {
        for (n, t) in t.got.lock().unwrap().drain(..) {
            pace.done(n, t)
        }
        let drawn = *t.drawn.lock().unwrap();
        if let Some((n, t)) = drawn {
            pace.shown(n, t)
        }
        let free = if smart {
            pace.free()
        } else {
            seq.wrapping_sub(t.ack.load(SeqCst)) <= 2 // 相手が描き終えていない絵は 2 枚まで
        };
        if free || !t.alive() {
            return t.alive();
        }
        if since.elapsed() > Duration::from_secs(20) || !o.pass(Duration::from_millis(2)) {
            return false;
        }
    }
}
const LOCKED: &str =
    "相手の画面にいま入れません。ロック中か、許可を求める画面が出ています。解けたら自動で映ります";

/// ok は、まだ登録が残っているか。取り消されたら 3 秒以内に切る
pub(crate) fn show(s: TcpStream, se: Session, ok: impl Fn() -> bool) {
    let Session { tx, rx, .. } = se;
    let Ok(r) = s.try_clone() else { return };
    let _ = s.set_read_timeout(Some(Duration::from_secs(40)));
    let t = Arc::new(Talk {
        on: AtomicBool::new(true),
        ack: AtomicU32::new(0),
        drawn: Mutex::default(),
        got: Mutex::default(),
        quality: AtomicU8::new(75),
        can: AtomicU8::new(0),
        fresh: AtomicBool::new(false),
        acts: AtomicU32::new(0),
        beat: Mutex::default(),
    });
    let (say, said) = channel();
    let (mut eye, hand, desk) = ui::open(say);
    let hand = Arc::new(Mutex::new(hand));
    let (t1, h1) = (t.clone(), hand.clone());
    std::thread::spawn(move || let_go(&t1, &h1));
    let t1 = t.clone();
    let reader = std::thread::spawn(move || listen(r, rx, &t1, hand, desk));
    let mut o = Sender { s, tx, said };
    send_pictures(&mut o, &t, &mut eye, ok);
    let _ = o.s.shutdown(Shutdown::Both);
    let _ = reader.join();
}
fn send_pictures(o: &mut Sender, t: &Talk, eye: &mut ui::Eye, ok: impl Fn() -> bool) {
    let mut pace = Pace::default();
    let mut seq = 0u32;
    let mut size = (0, 0); // 伝えてある大きさ。(1, 1) は「入れない」と伝えたあと
    let mut dark: Option<Instant> = None;
    let mut film: Option<Instant> = None;
    let mut acts = 0;
    let (mut last, mut moved, mut checked) = (Instant::now(), Instant::now(), Instant::now());
    while t.alive() {
        let now = Instant::now();
        if !o.flush() {
            return;
        }
        if checked.elapsed() > Duration::from_secs(3) {
            checked = now;
            if !ok() {
                return;
            }
        }
        let Some((w, h, mut f)) = eye.look(
            t.quality.load(SeqCst),
            t.can.load(SeqCst),
            pace.room(),
            t.fresh.swap(false, SeqCst),
        ) else {
            let wait = if size == (1, 1) { 5 } else { 2 };
            if dark.get_or_insert(now).elapsed() > Duration::from_secs(wait) {
                size = (1, 1);
                dark = Some(now);
                let m = match eye.why() {
                    w if w.is_empty() => LOCKED.into(),
                    w => format!("相手の画面を映せません: {w}"),
                };
                if !o.put(&[&[3u8][..], m.as_bytes()].concat()) {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        dark = None;
        if (w, h) != size {
            size = (w, h);
            if !o.put(&hello(w, h, &os::name())) {
                return;
            }
        }
        let kind = f[0];
        if kind == 11 {
            film = Some(now)
        }
        let still = f.len() <= if kind == 10 { 6 } else { 5 };
        let a = t.acts.load(SeqCst);
        if !still || a != acts {
            moved = now;
            acts = a
        }
        // 変わりがなくても、5 秒に 1 回は送る（生きている合図）
        if !still || last.elapsed() > Duration::from_secs(5) {
            seq += 1;
            last = Instant::now();
            f[1..5].copy_from_slice(&seq.to_le_bytes());
            if f.len() > MAX || !o.put(&f) {
                return;
            }
            pace.sent(seq, f.len(), last);
            let smart = kind >= 10 && t.can.load(SeqCst) & CAN_ROUGH != 0;
            if !wait_drawn(o, t, &mut pace, seq, smart) {
                return;
            }
        }
        // 絵も操作も止まっていれば、見に行く回数を減らす（操作が来たらすぐ戻る）
        let idle = moved.elapsed() > Duration::from_secs(2);
        let after_film =
            kind == 10 && film.is_some_and(|x| x.elapsed() < Duration::from_millis(500));
        let every = Duration::from_micros(match (kind, after_film, idle, still) {
            (11, ..) => 15_500,
            (_, true, ..) => 5_000,
            (_, _, true, _) => 120_000,
            (.., true) => 30_000,
            _ => 33_000,
        });
        let least = Duration::from_millis(if kind == 11 { 0 } else { 3 });
        loop {
            let mut left = (now + every).saturating_duration_since(Instant::now());
            if idle {
                if t.acts.load(SeqCst) != acts {
                    break;
                }
                left = left.min(Duration::from_millis(8))
            }
            if !o.pass(left.max(least)) {
                return;
            }
            if left.is_zero() {
                break;
            }
        }
    }
}
