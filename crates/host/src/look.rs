//! 線 1 本のための目。変わった所だけを送る絵にし、動き続けたら動画にする
use super::*;

/// 線 1 本が、どの画面を見ているか。手（操作）と目（取り込み）で分け合う。want は、いま選ばれた番号（ALL・MAIN も。目が受け取ったら KEEP に戻す）、at は見せている所の左上（並べたときの場所）
pub struct Spot {
    pub want: AtomicU8,
    /// Linux: この線の画面を受け持つ係の番号。操作は、必ず自分の線の係へ送る（2 台が別々の画面を見ていることがある）
    pub desk: AtomicU64,
    at: Mutex<(i32, i32, u32, u32)>,
}
impl Default for Spot {
    fn default() -> Self {
        Spot {
            want: AtomicU8::new(KEEP),
            desk: AtomicU64::new(0),
            at: Mutex::default(),
        }
    }
}
impl Spot {
    pub fn put(&self, r: (i32, i32, u32, u32)) {
        *self.at.lock().unwrap() = r
    }
    pub fn at(&self) -> (i32, i32, u32, u32) {
        *self.at.lock().unwrap()
    }
}
pub const KEEP: u8 = 253;
/// 選んだ画面は、番号でなく名前で覚える（抜き差しや並べ替えで番号がずれても、同じ画面を見続ける）。空なら主の画面、「*」なら全部
#[cfg_attr(feature = "demo", allow(dead_code))]
pub(crate) fn called(k: u8, names: &[String]) -> String {
    if k == ALL {
        "*".into()
    } else {
        names.get(k as usize).cloned().unwrap_or_default()
    }
}
#[cfg_attr(feature = "demo", allow(dead_code))]
pub(crate) fn whose(want: &str, names: &[String]) -> u8 {
    match want {
        "" => MAIN,
        "*" => ALL,
        w => names.iter().position(|n| n == w).map_or(MAIN, |i| i as u8),
    }
}
#[cfg(test)]
#[test]
pub(crate) fn a_screen_keeps_its_name() {
    let n = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
    let w = called(1, &n("a b c"));
    assert_eq!(
        [
            whose(&w, &n("a b c")),
            whose(&w, &n("b c")),
            whose(&w, &n("a c")),
            whose(&called(ALL, &n("a b")), &n("a")),
            whose(&called(9, &n("a")), &n("a"))
        ],
        [1, 0, MAIN, ALL, MAIN]
    )
}
/// 1 つの線のための目。変わった所だけを送る絵にし、動き続けたら動画にする
pub struct Look {
    spot: Arc<Spot>,
    /// 端末に知らせてある、画面の一覧といまの番号
    told: (u8, Vec<Pane>),
    scr: os::Screen,
    d: Differ,
    size: (usize, usize),
    say: Arc<dyn Fn(Vec<u8>) -> bool + Send + Sync>,
    sound: Option<Arc<AtomicBool>>,
    end: Arc<AtomicBool>,
    arrow: bool,
    film: Film,
}
impl Drop for Look {
    fn drop(&mut self) {
        self.end.store(true, SeqCst);
        if let Some(s) = &self.sound {
            s.store(true, SeqCst)
        }
    }
}
/// 動画にするかどうか。大きく動き続けたら始め、おさまったら終える
#[derive(Default)]
pub(crate) struct Film {
    /// 大きく動いた時刻（この 1.5 秒）
    hot: std::collections::VecDeque<Instant>,
    /// 動画を送っている最中か
    on: bool,
    /// 静かになり始めた時刻
    calm: Option<Instant>,
    /// 頼んである大きさと枚数・それを決めた時刻
    plan: Option<(usize, usize, u32)>,
    since: Option<Instant>,
    /// 次の 1 枚は、前に頼らない絵で
    key: bool,
    /// 相手が開けて、こちらに回路がある種類（CAN_H264・CAN_HEVC）
    kind: u8,
}
/// 回線の太さ（ビット/秒）から、動画の大きさと 1 秒の枚数を選ぶ。なめらかさ（60 枚）を先に守り、狭ければ小さくする。now は今の選び方（行ったり来たりしないよう、上げるのは余裕があるときだけ）
/// 回路に入る大きさ（H.264 はたいてい 4096×2304 まで、H.265 は 8192×4320 まで）を超える画面は、収まるように縮める
pub(crate) fn plan(
    w: usize,
    h: usize,
    bps: f64,
    now: Option<(usize, usize, u32)>,
    hevc: bool,
) -> (usize, usize, u32) {
    let (mw, mh) = if hevc { (8192, 4320) } else { (4096, 2304) };
    let top = (mw as f64 / w as f64).min(mh as f64 / h as f64).min(1.0);
    let f = |k: f64, fps: u32| {
        let k = k * top;
        let g = |v: usize, m: usize| (((v as f64 * k / 16.0).round() as usize) * 16).clamp(64, m);
        (g(w, mw), g(h, mh), fps)
    };
    let l = [
        f(1.0, 60),
        f(0.75, 60),
        f(0.5, 60),
        f(0.5, 30),
        f(0.375, 30),
    ];
    let l = [
        if w % 2 == 0 && h % 2 == 0 && w <= mw && h <= mh {
            (w, h, 60)
        } else {
            l[0]
        },
        l[1],
        l[2],
        l[3],
        l[4],
    ];
    let need = |p: &(usize, usize, u32)| (p.0 * p.1) as f64 * p.2 as f64 * 0.035;
    let i = l.iter().position(|p| need(p) <= bps).unwrap_or(4);
    if let Some(c) = now.and_then(|n| l.iter().position(|p| *p == n)) {
        if i < c && need(&l[i]) * 1.4 > bps {
            return l[c];
        }
    }
    l[i]
}
impl Look {
    /// 映せないわけ（分からなければ空）
    pub fn why(&self) -> String {
        self.scr.why()
    }
    pub fn new(say: impl Fn(Vec<u8>) -> bool + Send + Sync + 'static, spot: Arc<Spot>) -> Self {
        Look {
            scr: os::Screen::new(spot.clone()),
            spot,
            told: (MAIN, vec![]),
            d: Differ::new(0, 0),
            size: (0, 0),
            say: Arc::new(say),
            sound: None,
            end: Default::default(),
            arrow: false,
            film: Film::default(),
        }
    }
    /// 1 枚見て、送る物にする。返すのは 幅・高さ・送る絵（通し番号は 0 のまま。中身が空なら変わりなし）。映せないときは None
    /// can は端末にできること（CAN_…）、room は 1 枚で送ってよい量（線で 80 ミリ秒ぶん）、again は前に頼らない絵からやり直す合図
    pub fn look(
        &mut self,
        q: u8,
        can: u8,
        room: usize,
        again: bool,
    ) -> Option<(u16, u16, Vec<u8>)> {
        self.arrow_and_sound(can);
        self.follow_pick();
        let wait = if self.film.on { 12 } else { 0 };
        let Some((w, h, part)) = self.scr.peek(!self.arrow, wait) else {
            self.size = (0, 0);
            self.film = Film::default();
            return None;
        };
        if (w, h) != self.size {
            self.size = (w, h);
            self.d = Differ::new(w, h);
            self.film = Film::default();
            self.scr.film_stop()
        }
        self.d.quality(q);
        let done = |m| Some((w as u16, h as u16, m));
        let smart = can & (CAN_SHIFT | CAN_ROUGH) == CAN_SHIFT | CAN_ROUGH;
        if let Some(m) = self.film(part, can, room, smart, again)? {
            return done(m);
        }
        if part == Some(0.0) && smart && !self.d.unfinished() {
            return done(frame2(0, &[], &[]));
        }
        let px = grab(&mut self.scr, &mut self.size)?;
        if can & CAN_SHIFT == 0 {
            return done(frame(0, &self.d.step(px, q)));
        }
        let m = self.d.shift(px);
        let t = if smart {
            self.d.fit(px, q, room).0
        } else {
            self.d.step(px, q)
        };
        if self.d.moved() > 0.2 && self.film.kind != 0 {
            self.film.hot.push_back(Instant::now())
        }
        done(frame2(0, &m, &t))
    }
    /// 矢印を自分で描ける端末には、絵に描き込まず、場所と形だけを別の糸からすぐ送る。音は、ほしい間だけ
    fn arrow_and_sound(&mut self, can: u8) {
        if can & CAN_CURSOR != 0 && os::Pointer::HAVE && !self.arrow {
            self.arrow = true;
            let (say, spot, end) = (self.say.clone(), self.spot.clone(), self.end.clone());
            std::thread::spawn(move || {
                let mut p = os::Pointer::new(spot);
                while !end.load(SeqCst) {
                    if !p.poll().into_iter().all(|m| say(m)) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(8))
                }
            });
        }
        if (can & (CAN_SOUND | CAN_WAVE) != 0) == self.sound.is_some() {
            return;
        }
        if let Some(s) = self.sound.take() {
            return s.store(true, SeqCst);
        }
        let end = Arc::new(AtomicBool::new(false));
        self.sound = Some(end.clone());
        let say = self.say.clone();
        let (aac, wave) = (can & CAN_SOUND != 0, can & CAN_WAVE != 0);
        std::thread::spawn(move || {
            os::sound(&end, aac, wave, move |k, d| say([&[k][..], &d].concat()))
        });
    }
    /// 選ばれた画面に替える。画面の一覧は、変わったときだけ知らせる（1 枚だけの機械では、何も送らない）
    fn follow_pick(&mut self) {
        let k = self.spot.want.swap(KEEP, SeqCst);
        if k != KEEP && self.scr.choose(k) {
            self.size = (0, 0);
            self.film = Film::default();
            self.scr.film_stop()
        }
        let l = self.scr.screens();
        if l != self.told && !l.1.is_empty() {
            if l.1.len() > 1 || self.told.1.len() > 1 {
                (self.say)(panes(l.0, &l.1));
            }
            self.told = l
        }
    }
    /// 動画の番なら、その 1 枚。ふつうの絵の番なら Some(None)。絵を取れなくなったら None
    fn film(
        &mut self,
        part: Option<f32>,
        can: u8,
        room: usize,
        smart: bool,
        again: bool,
    ) -> Option<Option<Vec<u8>>> {
        let kind = can & self.scr.films();
        let bps = room as f64 / 0.08 * 8.0 * 0.7;
        if self.film.kind != kind && !(self.film.kind == 0 && self.film.plan.is_none()) {
            // 端末が「この種類は開けなかった」と言ってきたら、ほかの種類でやり直す
            if self.film.on {
                self.settle()?
            }
            self.film = Film::default();
            self.scr.film_stop()
        }
        self.film.kind = kind;
        self.film.key |= again;
        if !smart || kind == 0 {
            return Some(None);
        }
        if !self.film.on {
            self.film_wanted(bps);
            return Some(None);
        }
        let now = Instant::now();
        let f = &mut self.film;
        if part.unwrap_or(1.0) >= 0.08 {
            f.calm = None
        } else if f.calm.get_or_insert(now).elapsed() > Duration::from_millis(350) {
            f.on = false;
            f.hot.clear();
            f.calm = None;
            f.since = Some(now);
            self.settle()?;
            return Some(None);
        }
        if part == Some(0.0) {
            return Some(Some(frame2(0, &[], &[])));
        }
        // 回線に合わせて大きさを変える。新しい大きさの用意ができるまでは、前の大きさのまま続く
        let want = plan(self.size.0, self.size.1, bps, f.plan, kind & CAN_HEVC != 0);
        if Some(want) != f.plan && f.since.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            f.plan = Some(want);
            f.since = Some(now);
            self.scr.film_start(kind, want, bps as u32)
        }
        let key = std::mem::take(&mut self.film.key);
        if let Some((v, hevc, key)) = self.scr.film(bps.clamp(250e3, 28e6) as u32, key) {
            return Some(Some(film(0, hevc, key, &v)));
        }
        // 回路が使えなくなった
        self.film.on = false;
        self.film.plan = None;
        self.settle()?;
        Some(None)
    }
    /// 動き続けているか見て、回路を用意し、できたら次から動画にする。長く静かなら回路を放す
    fn film_wanted(&mut self, bps: f64) {
        let f = &mut self.film;
        let old = |t: &Instant| t.elapsed() > Duration::from_millis(1500);
        while f.hot.front().is_some_and(old) {
            f.hot.pop_front();
        }
        let busy = f.hot.len() >= 3 && f.hot[0].elapsed() > Duration::from_millis(250);
        if busy && f.plan.is_none() {
            let p = plan(self.size.0, self.size.1, bps, None, f.kind & CAN_HEVC != 0);
            f.plan = Some(p);
            f.since = Some(Instant::now());
            self.scr.film_start(f.kind, p, bps as u32)
        }
        if busy && self.scr.film_ready() {
            f.on = true;
            f.key = true;
            f.calm = None
        } else if f.hot.is_empty()
            && f.plan.is_some()
            && f.since
                .is_some_and(|t| t.elapsed() > Duration::from_secs(15))
        {
            f.plan = None;
            self.scr.film_stop()
        }
    }
    /// 動画から、ふつうの絵に戻る。いま出ているのは動画の粗い絵なので、全部を仕上げ直す
    fn settle(&mut self) -> Option<()> {
        let px = grab(&mut self.scr, &mut self.size)?;
        self.d.settle(px);
        Some(())
    }
}
/// いまの絵。取れない・大きさが合わないときは、次に全部を送り直すように印を付ける（端末に古い絵が残らないように）
fn grab<'a>(scr: &'a mut os::Screen, size: &mut (usize, usize)) -> Option<&'a [u8]> {
    let need = size.0 * size.1 * 4;
    match scr.pixels() {
        Some(p) if p.len() == need => Some(p),
        _ => {
            *size = (0, 0);
            None
        }
    }
}
