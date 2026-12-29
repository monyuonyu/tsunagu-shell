//! 画面を見る線。相手（tsunagu）の画面を受け取り、操作とクリップボードを送る。窓の作りには関わらない
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering::SeqCst},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant, SystemTime},
};
use tsunagu_net::{
    core::proto::{Session, Tx, MAX},
    *,
};
/// 窓への知らせ
pub enum Tell {
    Size(usize, usize, String),
    /// ずらし（左・元の上・先の上・幅・高さ）。次の Tiles より先に当てる
    #[allow(dead_code)]
    Shift(Vec<[u16; 5]>),
    /// 絵（場所と JPEG）。描き終えたら ack(番号)
    #[allow(dead_code)]
    Tiles(u32, Vec<(i32, i32, i32, i32, Vec<u8>)>),
    Say(String),
    /// 相手の画面に入れない
    Dark(String),
    End(String),
    /// 相手がコピーした物を、手元のクリップボードへ
    Text(String),
    /// 数は、相手が渡せなかった物
    Files(Vec<PathBuf>, u16),
    /// 手元の中身を相手に入れ終えたか（だめなら、次の Ctrl＋V でもう一度渡す）
    #[allow(dead_code)]
    Gave(bool),
    /// 画像（PNG）
    #[allow(dead_code)]
    Image(Vec<u8>),
    /// 音（左右の順の 16 ビット、48000 回）
    #[allow(dead_code)]
    Sound(Vec<i16>),
    /// 相手はコピーしたが、手元へ写せなかった（次の Ctrl＋V で、古い手元の中身を貼らないため）
    Lost(String),
    /// 相手の矢印の形が変わった（CAN_CURSOR を伝えたときだけ来る）
    #[allow(dead_code)]
    Arrow(Arrow),
    /// 相手の画面の一覧と、いま見ている番号（ALL なら全部）。2 枚以上のときと、変わったときだけ来る
    Panes(u8, Vec<Pane>),
    /// 動画の 1 枚（H.265 か・前に頼らない絵か・中身）。開けたかを返す: 0 描いた・1 頼らない絵がほしい・2 開けない
    #[allow(dead_code)]
    Film(bool, bool, Vec<u8>, Sender<u8>),
}
pub enum Job {
    Reply(Vec<u8>),
    /// 相手のコピーを待つ。待つ用意ができたら合図
    Copy(Sender<()>),
    /// 文字を入れて、相手で Ctrl＋V
    Text(String),
    /// 送るファイル。true なら、入れたあとに相手で Ctrl＋V
    Files(Vec<PathBuf>, bool),
    /// 画像（PNG）を入れて、相手で Ctrl＋V
    #[allow(dead_code)]
    Image(Vec<u8>),
    Stop,
}
/// 送る順番待ち。書くのは 1 つの糸だけで、操作（fast）を、送っているファイル（slow）より先に出す
struct Post {
    q: Mutex<Queue>,
    c: Condvar,
}
#[derive(Default)]
struct Queue {
    fast: VecDeque<Vec<u8>>,
    slow: VecDeque<Vec<u8>>,
    /// これ以上は受け付けない（残りの fast を出したら終わる）・書く糸が終わった
    end: bool,
    dead: bool,
}
impl Post {
    fn put(&self, m: &[u8]) -> bool {
        let Ok(mut q) = self.q.lock() else {
            return false;
        };
        if q.end || q.dead {
            return false;
        }
        match q.fast.back_mut() {
            Some(l) if m[0] == 0x11 && l[0] == 0x11 => l.copy_from_slice(m), // 矢印の場所は、最後の 1 つでよい
            _ => q.fast.push_back(m.into()),
        }
        self.c.notify_all();
        true
    }
    /// ファイルの中身。溜めすぎないように、空くまで待つ
    fn put_slow(&self, m: &[u8]) -> bool {
        let Ok(q) = self.q.lock() else { return false };
        let Ok(mut q) = self
            .c
            .wait_while(q, |q| q.slow.len() >= 4 && !q.end && !q.dead)
        else {
            return false;
        };
        if q.end || q.dead {
            return false;
        }
        q.slow.push_back(m.into());
        self.c.notify_all();
        true
    }
    fn run(&self, mut s: TcpStream, mut tx: Tx) {
        loop {
            let Ok(q) = self.q.lock() else { break };
            let idle = |q: &mut Queue| q.fast.is_empty() && q.slow.is_empty() && !q.end;
            let Ok(mut q) = self.c.wait_while(q, idle) else {
                break;
            };
            let m = match q.fast.pop_front() {
                Some(m) => m,
                None if q.end => break,
                None => q.slow.pop_front().unwrap_or_default(),
            };
            drop(q);
            self.c.notify_all();
            if !m.is_empty() && write(&mut s, &mut tx, &m).is_none() {
                break;
            }
        }
        let _ = s.shutdown(Shutdown::Both);
        if let Ok(mut q) = self.q.lock() {
            q.dead = true
        }
        self.c.notify_all()
    }
    /// 押していた物を離す合図などを出しきってから切る（相手が受け取らないときは、0.5 秒であきらめる）
    fn close(&self) {
        if let Ok(mut q) = self.q.lock() {
            q.end = true;
            self.c.notify_all();
            let _ = self
                .c
                .wait_timeout_while(q, Duration::from_millis(500), |q| !q.dead);
        }
    }
}
#[derive(Clone)]
pub struct Line {
    post: Arc<Post>,
    /// 最後に「描いた」と伝えた番号（生きている合図に使う）
    drawn: Arc<AtomicU32>,
    pub job: Sender<Job>,
    /// 押している物。ある間は 0.5 秒ごとに知らせる（途切れたら、相手が 4 秒で離す）
    held: Arc<Mutex<std::collections::HashSet<(u8, u16)>>>,
    /// いま伝えてある、できること（CAN_…）
    can: Arc<std::sync::atomic::AtomicU8>,
}
impl Line {
    pub fn send(&self, m: &[u8]) -> bool {
        let k = match m {
            [0x12, b, d] => Some(((0x12, *b as u16), *d)),
            [0x14, a, b, d] => Some(((0x14, u16::from_le_bytes([*a, *b])), *d)),
            _ => None,
        };
        if let (Some((k, d)), Ok(mut h)) = (k, self.held.lock()) {
            if d != 0 {
                h.insert(k);
            } else {
                h.remove(&k);
            }
        }
        self.post.put(m)
    }
    pub fn ack(&self, n: u32) {
        self.drawn.store(n, SeqCst);
        self.send(&[&[0x10][..], &n.to_le_bytes()].concat());
    }
    pub fn mouse(&self, x: u16, y: u16) {
        self.send(&[&[0x11][..], &x.to_le_bytes(), &y.to_le_bytes()].concat());
    }
    pub fn button(&self, b: u8, d: bool) {
        self.send(&[0x12, b, d as u8]);
    }
    pub fn wheel(&self, x: i16, y: i16) {
        self.send(&[&[0x13][..], &x.to_le_bytes(), &y.to_le_bytes()].concat());
    }
    pub fn key(&self, k: u16, d: bool) {
        self.send(&[0x14, k as u8, (k >> 8) as u8, d as u8]);
    }
    pub fn text(&self, t: &str) {
        self.send(&[&[0x15][..], t.as_bytes()].concat());
    }
    /// 相手の Ctrl＋V。人が Ctrl を押したままなら、離したことにしない（続けて打つ Ctrl＋Z などが、ただの字になるため）
    pub fn paste(&self) {
        let held = self.held.lock().is_ok_and(|h| h.contains(&(0x14, 17)));
        if !held {
            self.key(17, true)
        }
        self.key(86, true);
        self.key(86, false);
        if !held {
            self.key(17, false)
        }
    }
    /// できることを足す・外す
    pub fn can(&self, bit: u8, on: bool) {
        let v = if on {
            self.can.fetch_or(bit, SeqCst) | bit
        } else {
            self.can.fetch_and(!bit, SeqCst) & !bit
        };
        self.send(&[0x1e, v]);
    }
    /// 見る画面を選ぶ（ALL なら全部を並べて）
    pub fn pick(&self, k: u8) {
        self.send(&[0x22, k]);
    }
    pub fn close(&self) {
        self.post.close()
    }
}
/// Ctrl＋Alt と一緒に打つ数字のキーが、どの画面を指すか（1〜9 が画面、0 が全部）。n は画面の数
pub fn which(k: u16, n: usize) -> Option<u8> {
    match k {
        _ if n < 2 => None,
        0x30 => Some(ALL),
        0x31..=0x39 if (k - 0x31) < n as u16 => Some((k - 0x31) as u8),
        _ => None,
    }
}
/// もらったファイルの知らせ
pub fn got(n: usize, skip: u16) -> String {
    let more = match skip {
        0 => String::new(),
        k => format!("（{k} 個は、相手が渡せませんでした）"),
    };
    format!("{n} 個のファイルをコピーしました{more}。手元で Ctrl＋V で貼れます")
}
/// 題名に足す、いま見ている画面
pub fn seeing(k: u8, n: usize) -> String {
    if n < 2 {
        String::new()
    } else if k == ALL {
        format!("［全部の画面（{n} 枚）・Ctrl＋Alt＋数字で切り替え］")
    } else {
        format!(
            "［画面 {}／{n}・Ctrl＋Alt＋数字で切り替え］",
            k as usize + 1
        )
    }
}
/// can は、この窓にできること（CAN_…）。0 なら伝えない
pub fn start(
    s: TcpStream,
    se: Session,
    can: u8,
    tell: impl Fn(Tell) + Send + Clone + 'static,
) -> Option<Line> {
    let Session { tx, mut rx, .. } = se;
    let mut r = s.try_clone().ok()?;
    r.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(20))).ok()?;
    let (job, jobs) = channel();
    let l = Line {
        post: Arc::new(Post {
            q: Mutex::default(),
            c: Condvar::new(),
        }),
        drawn: Default::default(),
        job: job.clone(),
        held: Default::default(),
        can: Arc::new(can.into()),
    };
    let post = l.post.clone();
    std::thread::spawn(move || post.run(s, tx));
    let (l2, t2) = (l.clone(), tell.clone());
    std::thread::spawn(move || courier(jobs, l2, t2));
    let l3 = l.clone();
    let l4 = l.clone();
    std::thread::spawn(move || {
        let mut t = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            if l3.held.lock().is_ok_and(|h| !h.is_empty()) {
                l3.send(&[0x1d]);
            }
            if l3.post.q.lock().is_ok_and(|q| q.end || q.dead) {
                return;
            }
            if t.elapsed().as_secs() >= 15 {
                t = Instant::now();
                l3.ack(l3.drawn.load(SeqCst))
            }
        }
    }); // 生きている合図
    std::thread::spawn(move || {
        let l3 = l4;
        let u = |d: &[u8], i: usize| u16::from_le_bytes([d[i], d[i + 1]]);
        let mut why = "切れました";
        let (mut bad, mut fine, mut asked) = (0, 0, None::<Instant>);
        while let Some(m) = read(&mut r, &mut rx, MAX) {
            match m.first() {
                Some(1) if m.len() >= 5 && u(&m, 1) > 0 && u(&m, 3) > 0 => {
                    if can != 0 {
                        l3.can(0, true);
                    }
                    tell(Tell::Size(
                        u(&m, 1) as usize,
                        u(&m, 3) as usize,
                        String::from_utf8_lossy(&m[5..]).into_owned(),
                    ))
                }
                Some(9)
                    if m.len() > 9
                        && (1..=256).contains(&u(&m, 5))
                        && (1..=256).contains(&u(&m, 7))
                        && m.len() - 9 == u(&m, 5) as usize * u(&m, 7) as usize * 4 =>
                {
                    tell(Tell::Arrow(Arrow {
                        hx: u(&m, 1),
                        hy: u(&m, 3),
                        w: u(&m, 5),
                        h: u(&m, 7),
                        px: m[9..].to_vec(),
                    }))
                }
                Some(14) => {
                    if let Some((k, v)) = unpanes(&m) {
                        tell(Tell::Panes(k, v))
                    }
                }
                Some(13) => {
                    if let Some(v) = wave::open(&m[1..]) {
                        tell(Tell::Sound(v))
                    }
                }
                Some(10) if m.len() >= 6 && m.len() >= 6 + m[5] as usize * 10 => {
                    l3.send(&[&[0x20][..], &m[1..5]].concat());
                    let i = 6 + m[5] as usize * 10;
                    let v: Vec<[u16; 5]> = m[6..i]
                        .chunks_exact(10)
                        .map(|c| [0, 2, 4, 6, 8].map(|k| u(c, k)))
                        .collect();
                    if !v.is_empty() {
                        tell(Tell::Shift(v))
                    }
                    let n = u32::from_le_bytes(m[1..5].try_into().unwrap());
                    tell(Tell::Tiles(n, tiles(&m[i..])));
                    if can != 0 {
                        l3.ack(n)
                    }
                }
                Some(2) if m.len() >= 5 => {
                    let n = u32::from_le_bytes(m[1..5].try_into().unwrap());
                    if can & CAN_GOT != 0 {
                        l3.send(&[&[0x20][..], &m[1..5]].concat());
                    }
                    tell(Tell::Tiles(n, tiles(&m[5..])));
                    if can != 0 {
                        l3.ack(n)
                    }
                }
                Some(11) if m.len() > 7 => {
                    l3.send(&[&[0x20][..], &m[1..5]].concat());
                    let (a, b) = channel();
                    let hevc = m[5] != 0;
                    tell(Tell::Film(hevc, m[6] != 0, m[7..].to_vec(), a));
                    match b.recv().unwrap_or(2) {
                        0 => {
                            fine += 1;
                            if fine > 60 {
                                bad = 0
                            }
                        }
                        k => {
                            if k == 2 {
                                bad += 1;
                                fine = 0
                            }
                            if bad >= 3 {
                                bad = 0;
                                l3.can(if hevc { CAN_HEVC } else { CAN_H264 }, false)
                            }
                            if asked.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
                                asked = Some(Instant::now());
                                l3.send(&[0x1f]);
                            }
                        }
                    }
                    l3.ack(u32::from_le_bytes(m[1..5].try_into().unwrap()))
                } // 3 回続けて開けなければ、その種類はやめて、ほかの形で送ってもらう
                Some(3) => tell(Tell::Dark(String::from_utf8_lossy(&m[1..]).into_owned())),
                Some(4) => {
                    why = "相手の画面で「いいえ」が押されました";
                    break;
                }
                Some(5..=7) => {
                    let _ = job.send(Job::Reply(m));
                }
                _ => (),
            }
        }
        l3.close();
        let _ = r.shutdown(Shutdown::Both);
        let _ = job.send(Job::Stop);
        tell(Tell::End(why.into()))
    });
    Some(l)
}

// ── クリップボードの係。頼まれた順に 1 つずつ
struct Desk {
    r: Receiver<Job>,
    later: VecDeque<Job>,
    l: Line,
}
impl Desk {
    fn next(&mut self) -> Option<Job> {
        self.later.pop_front().or_else(|| self.r.recv().ok())
    }
    /// 返事を待つ。その間に来た頼みは、あとに回す
    fn reply(&mut self, t: Duration, want: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        let end = Instant::now() + t;
        loop {
            match self
                .r
                .recv_timeout(end.saturating_duration_since(Instant::now()))
            {
                Ok(Job::Reply(m)) => {
                    if want(&m) {
                        return Some(m);
                    }
                }
                Ok(j) => self.later.push_back(j),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}
fn tiles(m: &[u8]) -> Vec<(i32, i32, i32, i32, Vec<u8>)> {
    let u = |i: usize| u16::from_le_bytes([m[i], m[i + 1]]) as i32;
    let mut v = vec![];
    let mut i = 0;
    while i + 12 <= m.len() {
        let n = u32::from_le_bytes(m[i + 8..i + 12].try_into().unwrap()) as usize;
        if n > m.len() - i - 12 {
            break;
        }
        v.push((
            u(i),
            u(i + 2),
            u(i + 4),
            u(i + 6),
            m[i + 12..i + 12 + n].to_vec(),
        ));
        i += 12 + n
    }
    v
}
pub fn size(n: u64) -> String {
    if n < 1 << 20 {
        format!("{} KB", n.div_ceil(1024))
    } else {
        format!("{:.1} MB", n as f64 / 1048576.0)
    }
}
fn courier(r: Receiver<Job>, l: Line, tell: impl Fn(Tell)) {
    let mut d = Desk {
        r,
        later: VecDeque::new(),
        l,
    };
    while let Some(j) = d.next() {
        match j {
            Job::Stop => return,
            Job::Reply(_) => (),
            Job::Text(t) => {
                let n =
                    d.l.send(&[&[0x17][..], t.as_bytes()].concat())
                        .then(|| {
                            d.reply(Duration::from_secs(5), |m| {
                                m[0] == 5 && matches!(m.get(1), Some(0 | 2 | 3))
                            })
                        })
                        .flatten()
                        .map_or(0, |m| m[1]);
                tell(Tell::Gave(n == 2 || n == 3));
                match n {
                    2 => d.l.paste(),
                    3 => tell(Tell::Say(
                        "サインインの画面なので、欄に打ち込みました".into(),
                    )),
                    _ => tell(Tell::Say(
                        "相手のクリップボードに入れられませんでした。もう一度試してください".into(),
                    )),
                }
            } // 入っていないのに貼ると、相手の古い中身が出てしまう
            Job::Files(v, now) => match up(&mut d, &v, &tell) {
                Ok(()) => {
                    tell(Tell::Gave(true));
                    if now {
                        d.l.paste();
                        tell(Tell::Say(String::new()))
                    } else {
                        tell(Tell::Say(
                            "相手に入れました。貼りたい場所で Ctrl＋V を押してください".into(),
                        ))
                    }
                }
                Err(e) => {
                    tell(Tell::Gave(false));
                    tell(Tell::Say(e))
                }
            },
            Job::Image(p) => {
                let head = [&[0x19][..], &(p.len() as u64).to_le_bytes(), b"image.png"].concat();
                let ok = d.l.post.put_slow(&head)
                    && p.chunks(PART)
                        .all(|c| d.l.post.put_slow(&[&[0x1a][..], c].concat()))
                    && d.l.post.put_slow(&[0x1b, 1])
                    && d.reply(Duration::from_secs(30), |m| {
                        m[0] == 5 && matches!(m.get(1), Some(2 | 9))
                    })
                    .is_some_and(|m| m[1] == 2);
                tell(Tell::Gave(ok));
                if ok {
                    d.l.paste()
                } else {
                    tell(Tell::Say("画像を渡せませんでした".into()))
                }
            }
            Job::Copy(go) => {
                d.l.send(&[0x18, 1]);
                let _ = go.send(());
                let lost = || Tell::Lost("相手のコピーを受け取れませんでした".into());
                let Some(m) = d.reply(Duration::from_secs(8), |m| m[0] == 5) else {
                    tell(lost());
                    continue;
                };
                match m.get(1) {
                    Some(1) => tell(Tell::Text(String::from_utf8_lossy(&m[2..]).into_owned())),
                    Some(5) if m.len() > 4 => match down(&mut d, &m, &tell) {
                        Ok(v) => {
                            tell(Tell::Say(String::new()));
                            tell(Tell::Files(v, u16::from_le_bytes([m[2], m[3]])))
                        }
                        Err(e) => tell(Tell::Lost(e)),
                    },
                    Some(0) => tell(lost()), // 大きすぎる文字など
                    Some(6) => tell(Tell::Lost(String::new())),
                    Some(8) => tell(Tell::Lost("渡せるファイルがありません".into())),
                    Some(10) if m.len() == 10 => {
                        let n = u64::from_le_bytes(m[2..10].try_into().unwrap());
                        let mut p = vec![];
                        while (p.len() as u64) < n && n <= 48 << 20 {
                            d.l.send(
                                &[&[0x1c, 255, 255][..], &(p.len() as u64).to_le_bytes()].concat(),
                            );
                            match d.reply(Duration::from_secs(30), |m| m[0] == 6 || m[0] == 7) {
                                Some(m) if m[0] == 6 && m.len() > 11 => {
                                    p.extend_from_slice(&m[11..])
                                }
                                _ => break,
                            }
                        }
                        tell(if p.len() as u64 == n {
                            Tell::Image(p)
                        } else {
                            Tell::Lost("画像をもらえませんでした".into())
                        })
                    }
                    _ => (),
                }
            }
        }
    }
}
/// 長い名前を縮めるのは、受け取る側（safe。終わりの種類は残す）
fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
/// ファイルの中身を送る、1 切れの大きさ
const PART: usize = 32 << 10;
/// フォルダーなら、中を全部たどって「フォルダー/中/ファイル」の名前を付ける（つながりは追わない）
fn walk(p: &Path, n: &str, o: &mut Vec<(PathBuf, String)>) -> std::io::Result<()> {
    if fs::metadata(p)?.is_file() {
        o.push((p.into(), n.into()));
        return Ok(());
    }
    if o.len() > 20_000 {
        return Ok(());
    }
    for x in fs::read_dir(p)? {
        let x = x?;
        let t = x.file_type()?;
        if t.is_file() || t.is_dir() {
            walk(&x.path(), &format!("{n}/{}", name(&x.path())), o)?
        }
    }
    Ok(())
}
fn up(d: &mut Desk, v: &[PathBuf], tell: &impl Fn(Tell)) -> Result<(), String> {
    let e = |p: &Path, e: std::io::Error| format!("{} を読めません（{e}）", p.display());
    let mut all = 0;
    let mut l: Vec<(PathBuf, String)> = vec![];
    for p in v {
        walk(p, &name(p), &mut l).map_err(|x| e(p, x))?
    }
    if l.len() > 20_000 {
        return Err("多すぎます（2 万個まで）".into());
    }
    if l.is_empty() {
        return Err("空のフォルダーです".into());
    }
    for p in &l {
        all += fs::metadata(&p.0).map_err(|x| e(&p.0, x))?.len()
    }
    if all > 4 << 30 {
        return Err("一度に送れるのは 4 GB までです".into());
    }
    let r = pour(d, &l, all, tell);
    if r.is_err() {
        // 取りやめ。わざと大きすぎる 1 つを告げて終わらせると、相手はここまでの分を捨てる（残すと、次に送る物と混ざる）
        d.l.post
            .put_slow(&[&[0x19][..], &u64::MAX.to_le_bytes(), b"x"].concat());
    }
    let sent = d.l.post.put_slow(&[0x1b]);
    let m = sent
        .then(|| {
            d.reply(Duration::from_secs(120), |m| {
                m[0] == 5 && matches!(m.get(1), Some(4 | 9))
            })
        })
        .flatten();
    r?;
    match m {
        Some(m) if m[1] == 4 => Ok(()),
        Some(m) => Err(format!(
            "相手が受け取れませんでした: {}",
            String::from_utf8_lossy(&m[2..])
        )),
        None => Err("相手から返事がありません".into()),
    }
}
/// 中身を順に流す
fn pour(d: &Desk, l: &[(PathBuf, String)], all: u64, tell: &impl Fn(Tell)) -> Result<(), String> {
    let e = |p: &Path, e: std::io::Error| format!("{} を読めません（{e}）", p.display());
    let gone = || "途中で切れました".to_string();
    let (mut done, mut t) = (0u64, Instant::now());
    let mut b = vec![0; PART];
    for (p, name) in l {
        let mut f = File::open(p).map_err(|x| e(p, x))?;
        let n = f.metadata().map_err(|x| e(p, x))?.len();
        let head = [&[0x19][..], &n.to_le_bytes(), name.as_bytes()].concat();
        if !d.l.post.put_slow(&head) {
            return Err(gone());
        }
        let mut left = n;
        while left > 0 {
            let k = f
                .read(&mut b[..PART.min(left as usize)])
                .map_err(|x| e(p, x))?;
            if k == 0 {
                return Err(format!("{} が、送っている間に短くなりました", p.display()));
            }
            if !d.l.post.put_slow(&[&[0x1a][..], &b[..k]].concat()) {
                return Err(gone());
            }
            left -= k as u64;
            done += k as u64;
            if t.elapsed().as_millis() > 150 {
                t = Instant::now();
                tell(Tell::Say(format!(
                    "送っています {}%（{}）",
                    done * 100 / all.max(1),
                    size(all)
                )))
            }
        }
    }
    Ok(())
}
/// 受け取った物の置き場。同じ機械のほかの人から見えない・ぶつからない所
fn own_temp() -> std::io::Result<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        extern "C" {
            fn getuid() -> u32;
        }
        let me = unsafe { getuid() };
        let p = std::env::temp_dir().join(format!("tsh-clip-{me}"));
        match fs::DirBuilder::new().mode(0o700).create(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
            _ => (),
        }
        let m = fs::symlink_metadata(&p)?;
        if !m.is_dir() || m.uid() != me || m.mode() & 0o77 != 0 {
            return Err(std::io::Error::other(format!(
                "{} は、ほかの人の物です",
                p.display()
            )));
        }
        Ok(p)
    }
    #[cfg(windows)]
    {
        let p = std::env::temp_dir().join("tsh-clip");
        fs::create_dir_all(&p)?;
        Ok(p)
    }
}
/// 相手がコピーしたファイルを、手元の一時フォルダへ写す
fn down(d: &mut Desk, m: &[u8], tell: &impl Fn(Tell)) -> Result<Vec<PathBuf>, String> {
    let l = String::from_utf8_lossy(&m[4..]).into_owned();
    let l: Vec<(String, u64)> = l
        .lines()
        .filter_map(|x| {
            x.rsplit_once('\t')
                .and_then(|(a, b)| Some((a.to_owned(), b.parse().ok()?)))
        })
        .collect();
    let all: u64 = l.iter().map(|x| x.1).sum();
    if all > 4 << 30 {
        return Err("一度にもらえるのは 4 GB までです".into());
    }
    let e = |e: std::io::Error| format!("手元に置けません（{e}）");
    let root = own_temp().map_err(e)?;
    for x in fs::read_dir(&root).map_err(e)?.flatten() {
        if x.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
            SystemTime::now()
                .duration_since(t)
                .is_ok_and(|d| d > Duration::from_secs(86400))
        }) {
            let _ = fs::remove_dir_all(x.path());
        }
    } // 1 日たった物は消す
    let dir = (0..100)
        .map(|n| root.join(format!("{}-{n}", now())))
        .find(|p| fs::create_dir(p).is_ok())
        .ok_or("手元に置けません")?;
    let (mut out, mut done, mut t) = (vec![], 0u64, Instant::now());
    let r = (|| {
        for (i, (n, len)) in l.iter().enumerate() {
            let s = safe(n);
            let mut p = dir.join(&s);
            let mut k = 2;
            while p.exists() {
                p = dir.join(format!("{k} {s}"));
                k += 1
            }
            let mut f = File::create_new(&p).map_err(e)?;
            let i = i as u16;
            let mut at = 0;
            let mut sent = 0;
            while at < *len {
                while sent < *len && sent < at + (4 << 20) {
                    d.l.send(&[&[0x1c][..], &i.to_le_bytes(), &sent.to_le_bytes()].concat());
                    sent += 1 << 20
                } // 4 つ先まで頼んでおく
                let m = d
                    .reply(Duration::from_secs(30), |m| m[0] == 6 || m[0] == 7)
                    .ok_or("途中で返事がなくなりました")?;
                if m[0] == 7
                    || m.len() < 11
                    || m[1..3] != i.to_le_bytes()
                    || m[3..11] != at.to_le_bytes()
                    || m.len() as u64 - 11 != (*len - at).min(1 << 20)
                {
                    return Err(format!("{n} を読めないか、途中で変わりました"));
                }
                f.write_all(&m[11..]).map_err(e)?;
                at += m.len() as u64 - 11;
                done += m.len() as u64 - 11;
                if t.elapsed().as_millis() > 150 {
                    t = Instant::now();
                    tell(Tell::Say(format!(
                        "もらっています {}%（{}）",
                        done * 100 / all.max(1),
                        size(all)
                    )))
                }
            }
            out.push(p)
        }
        Ok(())
    })();
    if let Err(e) = r {
        let _ = fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(out)
}
