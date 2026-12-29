//! 画面の取り込みと、動画の回路へ渡す所
use super::*;

/// 目と圧縮の受け渡し。いつも最新の 1 枚だけを置く（溜めない・目を待たせない）
#[derive(Default)]
pub(crate) struct Desk {
    /// 動画のとき、出す大きさ
    want: Option<(usize, usize)>,
    /// いまの絵をもう一度ほしい
    more: bool,
    px: Vec<u8>,
    w: usize,
    h: usize,
    n: u64,
    split: Vec<u8>,
    size: (usize, usize),
    k: u64,
}
pub(crate) type Shelf = Arc<(Mutex<Desk>, Condvar)>;
/// 絵を受け取る係。届いたらすぐ写すか分けるかして、GNOME に次を頼む。圧縮や送信は待たない
pub(crate) fn eye(
    node: Receiver<u32>,
    shelf: std::sync::Weak<(Mutex<Desk>, Condvar)>,
    dead: Arc<AtomicBool>,
    why: Why,
) {
    let _end = End(dead.clone());
    let go = || -> std::io::Result<()> {
        let Ok(n) = node.recv() else { return Ok(()) };
        let mut f = Flow::new(n)?;
        let mut spare = Vec::new();
        while !dead.load(SeqCst) {
            let Some(sh) = shelf.upgrade() else {
                return Ok(());
            };
            let (want, more) = {
                let mut g = sh.0.lock().unwrap();
                (g.want, std::mem::take(&mut g.more))
            };
            let mut take = |w: usize, h: usize, st: usize, d: &[u8]| {
                match want {
                    Some(o) => circuit::split(d, st, (w, h), o, &mut spare),
                    None => {
                        spare.resize(w * h * 4, 0);
                        for (o, n) in spare.chunks_exact_mut(w * 4).zip(d.chunks(st)) {
                            o.copy_from_slice(&n[..w * 4])
                        }
                    }
                }
                let mut g = sh.0.lock().unwrap();
                (g.w, g.h) = (w, h);
                if let Some(o) = want {
                    std::mem::swap(&mut g.split, &mut spare);
                    g.size = o;
                    g.k += 1
                } else {
                    std::mem::swap(&mut g.px, &mut spare);
                    g.n += 1
                }
                sh.1.notify_all()
            };
            if more {
                f.again(&mut take);
            }
            f.next(Duration::from_millis(if more { 0 } else { 15 }), &mut take)?;
        }
        Ok(())
    };
    if let Err(e) = go() {
        if !dead.load(SeqCst) {
            because(&why, &e, "画面の流れ（PipeWire）につながりません")
        }
    }
}
/// 圧縮する係。いつも次の 1 枚を仕上げて待つ（取りに来てから圧縮したのでは、送る待ち時間と圧縮の時間が足し算になる）。先回りは 1 枚だけ
pub(crate) struct Press {
    out: Receiver<(Vec<u8>, bool)>,
    qp: Arc<AtomicU32>,
    key: Arc<AtomicBool>,
}
impl Press {
    pub(crate) fn new(size: (usize, usize), shelf: &Shelf, qp: u32) -> Result<Press, String> {
        let mut e = Any::new(size.0, size.1)?;
        let (tx, out) = sync_channel(0);
        let (q, key) = (
            Arc::new(AtomicU32::new(qp)),
            Arc::new(AtomicBool::new(false)),
        );
        let (q2, k2, sh) = (q.clone(), key.clone(), Arc::downgrade(shelf));
        std::thread::spawn(move || {
            let (mut k, mut v) = (u64::MAX, vec![]);
            loop {
                let Some(sh) = sh.upgrade() else { return };
                let got = {
                    let g = sh
                        .1
                        .wait_timeout_while(sh.0.lock().unwrap(), Duration::from_millis(100), |d| {
                            d.k == k || d.size != size || d.want != Some(size)
                        })
                        .unwrap();
                    let mut g = g.0;
                    let ok = g.k != k && g.size == size && g.want == Some(size);
                    if ok {
                        k = g.k;
                        std::mem::swap(&mut v, &mut g.split)
                    }
                    ok
                };
                drop(sh);
                if !got && !(k2.load(SeqCst) && k != u64::MAX) {
                    if tx
                        .try_send((vec![], false))
                        .is_err_and(|e| matches!(e, TrySendError::Disconnected(_)))
                    {
                        return;
                    }
                    continue;
                }
                let first = k2.swap(false, SeqCst) || e.fresh();
                match if got { e.load_split(&v) } else { Ok(()) }
                    .and_then(|_| e.go(q2.load(SeqCst), first))
                {
                    Ok(o) => {
                        if tx.send((o, first)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        return;
                    }
                }
            }
        });
        Ok(Press { out, qp: q, key })
    }
}
pub struct Screen {
    id: u64,
    dead: Arc<AtomicBool>,
    shelf: Shelf,
    px: Vec<u8>,
    next: Vec<u8>,
    w: usize,
    h: usize,
    seen: u64,
    born: Instant,
    plan: Option<(usize, usize, u32)>,
    enc: Option<Press>,
    bad: bool,
    /// 動画を送っている最中か・仕上がった 1 枚・1 枚の狙いの大きさ（バイト）
    live: bool,
    one: Option<(Vec<u8>, bool)>,
    aim: f32,
    /// 見せられないわけと、続けて始められなかった回数・動画が続けて間に合わなかった回数
    why: Why,
    fell: u32,
    slow: u32,
    /// 選んだ画面の名前（crate::called）と、画面の一覧
    pick: String,
    list: List,
    spot: Arc<Spot>,
    /// 細かさと、直前の 1 枚の時刻・間隔のならし
    qp: f32,
    at: Instant,
    gap: f32,
}
impl Screen {
    /// 見せられないわけ（鍵がかかっているだけ・分からないときは空）
    pub fn why(&self) -> String {
        self.why.lock().unwrap().clone()
    }
    pub fn new(spot: Arc<Spot>) -> Self {
        Screen::with(Why::default(), 0, String::new(), spot, Shown::default())
    }
    /// 画面の一覧と、いま見せている番号
    pub fn screens(&self) -> (u8, Vec<Pane>) {
        let l = self.list.lock().unwrap();
        (l.now, l.panes.clone())
    }
    /// 見せる画面を替える。替えたら真
    pub fn choose(&mut self, k: u8) -> bool {
        let name = crate::called(k, &self.list.lock().unwrap().names);
        if name == self.pick {
            return false;
        }
        self.pick = name;
        {
            // 主の画面を見ていて、その番号を選んだときなど。いまの係が調べた物でなければ当てにしない
            let l = self.list.lock().unwrap();
            if l.fresh && l.now == k {
                return false;
            }
        }
        self.again(0);
        true
    }
    /// 係から始め直す。画面の一覧と、入れたファイルは引き継ぐ
    fn again(&mut self, fell: u32) {
        let old = std::mem::take(&mut *self.list.lock().unwrap());
        let list = Shown {
            redo: false,
            fresh: false,
            ..old
        };
        *self = Screen::with(
            self.why.clone(),
            fell,
            self.pick.clone(),
            self.spot.clone(),
            list,
        )
    }
    fn with(why: Why, fell: u32, pick: String, spot: Arc<Spot>, list: Shown) -> Self {
        static N: AtomicU64 = AtomicU64::new(1);
        let id = N.fetch_add(1, SeqCst);
        let (tx, rx) = channel();
        let (nt, node) = channel();
        let dead = Arc::new(AtomicBool::new(false));
        IN.lock().unwrap().push((id, tx));
        let (d, e) = (dead.clone(), dead.clone());
        let shelf: Shelf = Default::default();
        let s = Arc::downgrade(&shelf);
        let (w1, w2) = (why.clone(), why.clone());
        let list = Arc::new(Mutex::new(list));
        spot.desk.store(id, SeqCst);
        let l1 = list.clone();
        let p1 = pick.clone();
        std::thread::spawn(move || hand(rx, nt, d, w1, p1, l1));
        std::thread::spawn(move || eye(node, s, e, w2));
        let now = Instant::now();
        Screen {
            id,
            dead,
            shelf,
            px: vec![],
            next: vec![],
            w: 0,
            h: 0,
            seen: 0,
            born: now,
            plan: None,
            enc: None,
            bad: false,
            live: false,
            one: None,
            aim: f32::MAX,
            why,
            fell,
            slow: 0,
            pick,
            list,
            spot,
            qp: 28.0,
            at: now,
            gap: 0.05,
        }
    }
    /// 棚に用があるまで、t だけ待つ
    fn wait(&self, t: Duration, f: impl Fn(&Desk) -> bool) -> std::sync::MutexGuard<'_, Desk> {
        self.shelf
            .1
            .wait_timeout_while(self.shelf.0.lock().unwrap(), t, |d| !f(d))
            .unwrap()
            .0
    }
    /// いまの大きさと、変わった割合（分からなければ None）。鍵がかかると会話が閉じるので、3 秒おきに始め直す（解けたら自動で映る）
    pub fn peek(&mut self, _: bool, ms: u32) -> Option<(usize, usize, Option<f32>)> {
        if self.dead.load(SeqCst) {
            let fell = if self.seen > 0 { 0 } else { self.fell };
            let hopeless = !self.why.lock().unwrap().is_empty();
            let redo = self.list.lock().unwrap().redo;
            if redo || self.born.elapsed().as_secs() >= if hopeless && fell > 3 { 30 } else { 3 } {
                self.again(fell + 1)
            }
            return None;
        }
        {
            let l = self.list.lock().unwrap();
            self.spot.put(place(l.now, &l.panes).1)
        }
        let t = Duration::from_millis(ms as u64);
        // 動画の間は、動いた割合を直前の 1 枚の大きさで見る
        if self.live {
            let (now, size) = (
                {
                    let g = self.shelf.0.lock().unwrap();
                    (g.w, g.h)
                },
                (self.w, self.h),
            );
            if now != size {
                self.film_stop();
                return self.look(Duration::from_millis(300));
            }
            let end = Instant::now() + t.max(Duration::from_millis(1));
            while self.one.is_none() {
                match self
                    .enc
                    .as_ref()?
                    .out
                    .recv_timeout(end.saturating_duration_since(Instant::now()))
                {
                    Ok(v) if v.0.is_empty() => (),
                    Ok(v) => self.one = Some(v),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(_) => {
                        self.bad = true;
                        break;
                    }
                }
            }
            return Some((
                self.w,
                self.h,
                Some(match &self.one {
                    None => 0.0,
                    // 狙いよりずっと小さければ、ほとんど動いていない（細い回線では、動いていても 1 枚が小さい）
                    Some(v) if (v.0.len() as f32) < (self.aim * 0.4).min(3500.0) => 0.01,
                    _ => 0.5,
                }),
            ));
        }
        self.look(t)
    }
    /// 棚の新しい絵を取り、前の絵とどれだけ違うかを数える
    fn look(&mut self, t: Duration) -> Option<(usize, usize, Option<f32>)> {
        let seen = self.seen;
        let mut v = std::mem::take(&mut self.next);
        let (n, w, h) = {
            let mut g = self.wait(t, |d| d.n != seen);
            if g.n != seen {
                std::mem::swap(&mut v, &mut g.px)
            }
            (g.n, g.w, g.h)
        };
        self.next = v;
        if n == 0 {
            return None;
        }
        if seen == 0 {
            self.why.lock().unwrap().clear()
        }
        if n == seen {
            return Some((self.w, self.h, Some(0.0)));
        }
        self.seen = n;
        if self.next.len() != w * h * 4 {
            return None;
        }
        let part = if (w, h) != (self.w, self.h) || self.px.len() != self.next.len() {
            1.0
        } else {
            let seg = (w * 4).div_ceil(16);
            let (mut c, mut all) = (0, 0);
            for (a, b) in self.px.chunks(w * 64).zip(self.next.chunks(w * 64)) {
                let mut hit = 0u32;
                if a != b {
                    for (a, b) in a.chunks(w * 4).zip(b.chunks(w * 4)) {
                        for (i, (a, b)) in a.chunks(seg).zip(b.chunks(seg)).enumerate() {
                            if hit >> i & 1 == 0 && a != b {
                                hit |= 1 << i
                            }
                        }
                        if hit == 0xffff {
                            break;
                        }
                    }
                }
                c += hit.count_ones();
                all += 16
            }
            c as f32 / all as f32
        };
        std::mem::swap(&mut self.px, &mut self.next);
        (self.w, self.h) = (w, h);
        Some((w, h, Some(part)))
    }
    pub fn pixels(&mut self) -> Option<&[u8]> {
        if self.live {
            self.film_stop();
            self.look(Duration::from_millis(400))?;
        }
        Some(&self.px)
    }
    /// 動画の回路（H.264）。無い機械・使えない機械では 0
    pub fn films(&mut self) -> u8 {
        if !self.bad && circuit::ready() {
            tsunagu_net::CAN_H264
        } else {
            0
        }
    }
    pub fn film_start(&mut self, _: u8, p: (usize, usize, u32), _: u32) {
        let p = (p.0 & !1, p.1 & !1, p.2);
        if self.plan.is_some_and(|q| (q.0, q.1) == (p.0, p.1)) && self.enc.is_some() {
            return;
        }
        self.plan = Some(p);
        self.one = None;
        self.enc = Press::new((p.0, p.1), &self.shelf, self.qp as u32)
            .map_err(|e| eprintln!("{e}"))
            .ok();
        if self.enc.is_none() {
            let q = (p.0 / 32 * 16, p.1 / 32 * 16, p.2);
            self.enc = if q.0.min(q.1) >= 64 {
                Press::new((q.0, q.1), &self.shelf, self.qp as u32).ok()
            } else {
                None
            };
            if self.enc.is_some() {
                self.plan = Some(q)
            } else {
                self.bad = true
            }
        }
        if self.live {
            self.turn()
        }
    }
    /// 目に、出す大きさを伝える。止まっている画面でも 1 枚は出してもらう
    fn turn(&mut self) {
        let mut g = self.shelf.0.lock().unwrap();
        g.want = if self.live {
            self.plan.map(|p| (p.0, p.1))
        } else {
            None
        };
        if !self.live {
            self.seen = g.n // 動画に入る前後に置かれた、古い絵は使わない
        }
        g.more = true
    }
    pub fn film_ready(&mut self) -> bool {
        self.enc.is_some()
    }
    pub fn film_stop(&mut self) {
        self.enc = None;
        self.plan = None;
        self.one = None;
        if std::mem::take(&mut self.live) {
            self.turn()
        }
    }
    /// 仕上がっている 1 枚。出た量を見て、次からの細かさを変える
    pub fn film(&mut self, rate: u32, key: bool) -> Option<(Vec<u8>, bool, bool)> {
        if !self.live {
            self.live = true;
            self.one = None;
            let p = self.plan?;
            {
                let mut g = self.shelf.0.lock().unwrap();
                circuit::split(
                    &self.px,
                    self.w * 4,
                    (self.w, self.h),
                    (p.0, p.1),
                    &mut g.split,
                );
                g.size = (p.0, p.1);
                g.k += 1
            }
            self.turn();
            self.shelf.1.notify_all()
        }
        if key {
            self.enc.as_ref()?.key.store(true, SeqCst);
        }
        let end = Instant::now() + Duration::from_millis(400);
        let (v, first) = loop {
            if let Some(v) = self.one.take() {
                if !key || v.1 {
                    break v;
                }
            }
            if Instant::now() > end || self.bad {
                self.slow += 1;
                self.bad |= self.slow >= 4;
                self.film_stop();
                return None;
            }
            self.peek(false, 50)?;
            if !self.live {
                return None;
            }
        };
        let gap = self.at.elapsed().as_secs_f32().clamp(0.015, 0.2);
        self.at = Instant::now();
        self.gap += (gap - self.gap) * 0.1;
        self.slow = 0;
        self.aim = rate as f32 / 8.0 * self.gap;
        let want = self.aim * if first { 6.0 } else { 1.0 };
        let r = v.len() as f32 / want.max(500.0);
        self.qp = (self.qp
            + if r > 2.0 {
                3.0
            } else if r > 1.15 {
                1.0
            } else if r < 0.5 {
                -0.4
            } else {
                0.0
            })
        .clamp(25.0, 44.0); // 動いている間は細かくしすぎない（受け手が開くのも重くなる）。止まれば、くっきりした絵で仕上がる
        self.enc.as_ref()?.qp.store(self.qp.round() as u32, SeqCst);
        Some((v, false, first))
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.dead.store(true, SeqCst);
        IN.lock().unwrap().retain(|x| x.0 != self.id)
    }
}
