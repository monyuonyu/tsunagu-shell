//! Linux の窓。X の決まりで画面の係と直接話す（ほかの部品は使わない）。Wayland の机でも、XWayland を通して出る
//! 打った物は「どのキーか」で送る＝日本語の変換は相手の機械がする。文字とファイルのコピーは、両方の向きで渡す
use crate::{
    eye::{self, Canvas, Rect},
    line::{self, Job, Line, Tell},
    E,
};
use std::{
    io::Write,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::*},
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
pub use tsunagu_host::x::seat;
use tsunagu_host::{
    pulse::Player,
    uncircuit::{self, Dec},
    x::*,
};
use tsunagu_net::{CAN_CURSOR, CAN_GOT, CAN_H264, CAN_ROUGH, CAN_SHIFT, CAN_WAVE, CLIP};
const CAN: u8 = CAN_CURSOR | CAN_SHIFT | CAN_ROUGH | CAN_GOT;
const NAMES: [&str; 16] = [
    "WM_PROTOCOLS",
    "WM_DELETE_WINDOW",
    "_NET_WM_NAME",
    "UTF8_STRING",
    "CLIPBOARD",
    "TARGETS",
    "TSH_CLIP",
    "text/uri-list",
    "_NET_WM_STATE",
    "_NET_WM_STATE_FULLSCREEN",
    "x-special/gnome-copied-files",
    "text/plain;charset=utf-8",
    "INCR",
    "_NET_WM_PID",
    "image/png",
    "_NET_WM_ICON",
];
struct X {
    out: Mutex<UnixStream>,
    win: u32,
    gc: u32,
    root: u32,
    depth: u8,
    max: usize,
    a: [u32; 16],
    big: usize,
    size: Mutex<(usize, usize)>,
    cv: Mutex<Option<Canvas>>,
    /// 動画を開く係・写しより新しい絵があるか・描いた枚数。錠は cv を先に取る
    film: Mutex<(Option<Dec>, bool, u32)>,
    mine: Mutex<Vec<(u32, Vec<u8>)>>,
    /* いま見ている画面と、画面の数 */ scr: Mutex<(u8, usize)>,
    /// 相手の名前・題名に出している知らせ・その知らせを消す時
    note: Mutex<(String, String, Option<Instant>)>,
    last: AtomicU32,
    dead: AtomicBool,
    /// 音を鳴らす係（鳴らすときだけ）
    song: Mutex<Option<Player>>,
    /// 矢印の形を作る部品（X の RENDER の番号・色の並びの番号・いま使っている形の番号）
    pen: Option<(u8, u32)>,
    shape: AtomicU32,
}
impl X {
    fn put(&self, v: &[u8]) {
        if let Ok(mut s) = self.out.lock() {
            if s.write_all(v).is_err() {
                self.dead.store(true, SeqCst)
            }
        }
    }
    fn prop(&self, w: u32, p: u32, t: u32, f: u8, d: &[u8]) {
        self.put(&ask(
            18,
            0,
            &[w, p, t, f as u32, (d.len() / (f as usize / 8)) as u32],
            d,
        ))
    }
    /// 題名に、名前と知らせを出す
    fn title(&self) {
        let s = {
            let s = self.scr.lock().unwrap();
            line::seeing(s.0, s.1)
        };
        let t = {
            let n = self.note.lock().unwrap();
            if n.1.is_empty() {
                n.0.clone()
            } else {
                format!("{} — {}", n.1, n.0)
            }
        };
        self.prop(self.win, self.a[2], self.a[3], 8, (t + &s).as_bytes())
    }
    /// 知らせを 5 秒出す
    pub(crate) fn say(&self, m: &str) {
        self.note(m, Some(Instant::now() + Duration::from_secs(5)))
    }
    fn note(&self, m: &str, until: Option<Instant>) {
        let mut n = self.note.lock().unwrap();
        n.2 = until;
        if n.1 == m {
            return;
        }
        n.1 = m.into();
        drop(n);
        self.title()
    }
    /// 縦横の比を保って真ん中に置いたときの場所と大きさ
    fn place(&self, w: usize, h: usize) -> Rect {
        let (a, b) = *self.size.lock().unwrap();
        let (a, b) = (a.max(1), b.max(1));
        let (x, y) = if a * h <= b * w {
            (a, (a * h / w).max(1))
        } else {
            ((b * w / h).max(1), b)
        };
        let (x, y) = if x.abs_diff(w) <= 2 && a >= w && b >= h {
            (w, h)
        } else {
            (x, y)
        };
        Rect {
            x: (a - x.min(a)) / 2,
            y: (b - y.min(b)) / 2,
            w: x,
            h: y,
        }
    }
    fn paint(&self, c: &Canvas, r: Rect) {
        let p = self.place(c.w, c.h);
        let r = c.seen((p.w, p.h), r);
        if r.w == 0 || r.h == 0 {
            return;
        }
        let rows = ((self.max - 24) / (r.w * 4)).max(1);
        let mut y = 0;
        while y < r.h {
            let n = rows.min(r.h - y);
            let d = c.cut(
                (p.w, p.h),
                Rect {
                    x: r.x,
                    y: r.y + y,
                    w: r.w,
                    h: n,
                },
            );
            self.blit(p.x + r.x, p.y + r.y + y, r.w, &d);
            y += n
        }
    }
    /// 幅 w の絵を、窓の (x, y) に置く。大きければ何回かに分ける
    fn blit(&self, x: usize, y: usize, w: usize, d: &[u8]) {
        let rows = ((self.max - 24) / (w * 4)).max(1);
        for (i, d) in d.chunks(rows * w * 4).enumerate() {
            let mut m = Vec::with_capacity(d.len() + 24);
            m.extend([72, 2]);
            m.extend(w2(6 + d.len() / 4));
            m.extend(self.win.to_le_bytes());
            m.extend(self.gc.to_le_bytes());
            for v in [w, d.len() / (w * 4), x, y + i * rows] {
                m.extend(w2(v))
            }
            m.extend([0, self.depth, 0, 0]);
            m.extend(d);
            self.put(&m)
        }
    }
    /// 動画の 1 枚。窓の大きさに合わせて、じかに置く（写しには、要るときに後から入れる）。0 描いた・1 頼らない絵がほしい・2 開けない
    fn film(&self, key: bool, d: &[u8]) -> u8 {
        let Some((w, h)) = self.cv.lock().unwrap().as_ref().map(|c| (c.w, c.h)) else {
            return 1;
        };
        let mut f = self.film.lock().unwrap();
        if f.0.is_none() {
            if !key {
                return 1;
            }
            match Dec::new() {
                Ok(d) => f.0 = Some(d),
                Err(e) => {
                    note(&e);
                    return 2;
                }
            }
        }
        let p = self.place(w, h);
        let v = f.0.as_mut().unwrap();
        match v.one(d).and_then(|_| v.take(p.w, p.h)) {
            Ok(v) => {
                f.1 = true;
                f.2 += 1;
                self.blit(p.x, p.y, p.w, &v);
                0
            }
            Err(e) => {
                note(&e);
                f.0 = None;
                f.1 = false;
                2
            }
        }
    }
    /// 動画の最後の 1 枚を、写しに入れる（このあとの四角やずらしは、写しの上に重ねるため）
    fn settle(&self, c: &mut Canvas) {
        let mut f = self.film.lock().unwrap();
        if std::mem::take(&mut f.1) {
            if let Some(Ok(v)) = f.0.as_mut().map(|d| d.take(c.w, c.h)) {
                c.fill(v)
            }
        }
    }
    fn all(&self) {
        let mut g = self.cv.lock().unwrap();
        if let Some(c) = &mut *g {
            self.settle(c)
        }
        let (a, b) = *self.size.lock().unwrap();
        let bar = |v: &[[usize; 4]]| {
            let t: Vec<u8> = v
                .iter()
                .filter(|r| r[2] > 0 && r[3] > 0)
                .flat_map(|r| r.iter().flat_map(|x| w2(*x)).collect::<Vec<_>>())
                .collect();
            if !t.is_empty() {
                self.put(&ask(70, 0, &[self.win, self.gc], &t))
            }
        };
        match &*g {
            Some(c) => {
                let p = self.place(c.w, c.h);
                bar(&[
                    [0, 0, a, p.y],
                    [0, p.y + p.h, a, b.saturating_sub(p.y + p.h)],
                    [0, p.y, p.x, p.h],
                    [p.x + p.w, p.y, a.saturating_sub(p.x + p.w), p.h],
                ]);
                self.paint(
                    c,
                    Rect {
                        x: 0,
                        y: 0,
                        w: c.w,
                        h: c.h,
                    },
                )
            }
            None => bar(&[[0, 0, a, b]]),
        }
    }
    /// 窓の上の矢印を、相手の矢印と同じ形にする（指・縦棒・大きさを変える両矢印など）。大きさは相手のまま
    fn arrow(&self, a: &tsunagu_net::Arrow) {
        let Some((r, f)) = self.pen else { return };
        let (w, h) = (a.w as usize, a.h as usize);
        if a.px.len() != w * h * 4 || a.px.len() + 64 > self.max {
            return;
        }
        let old = self.shape.load(SeqCst);
        let (pix, gc, pic) = (self.win + 2, self.win + 3, self.win + 4);
        let new = self.win + if old == self.win + 5 { 6 } else { 5 };
        let d: Vec<u8> =
            a.px.chunks(4)
                .flat_map(|p| {
                    let m = |c: u8| ((c as u32 * p[3] as u32 + 127) / 255) as u8;
                    [m(p[2]), m(p[1]), m(p[0]), p[3]]
                })
                .collect();
        let mut v = ask(53, 32, &[pix, self.win, (w | h << 16) as u32], &[]);
        v.extend(ask(55, 0, &[gc, pix, 0], &[]));
        v.extend(ask(72, 2, &[pix, gc, (w | h << 16) as u32, 0, 32 << 8], &d));
        v.extend(ask(r, 4, &[pic, pix, f, 0], &[]));
        v.extend(ask(
            r,
            27,
            &[
                new,
                pic,
                a.hx.min(a.w - 1) as u32 | (a.hy.min(a.h - 1) as u32) << 16,
            ],
            &[],
        ));
        v.extend(ask(2, 0, &[self.win, 1 << 14, new], &[]));
        if old != 0 {
            v.extend(ask(95, 0, &[old], &[]))
        }
        v.extend(ask(r, 7, &[pic], &[]));
        v.extend(ask(60, 0, &[gc], &[]));
        v.extend(ask(54, 0, &[pix], &[]));
        self.put(&v);
        self.shape.store(new, SeqCst)
    }
    fn own(&self, v: Vec<(u32, Vec<u8>)>) {
        *self.mine.lock().unwrap() = v;
        self.put(&ask(
            22,
            0,
            &[self.win, self.a[4], self.last.load(SeqCst)],
            &[],
        ))
    }
    fn text(&self, t: &str) {
        self.own(
            [3, 11, 31]
                .iter()
                .map(|k| {
                    (
                        if *k == 31 { 31 } else { self.a[*k] },
                        t.as_bytes().to_vec(),
                    )
                })
                .collect(),
        )
    }
    fn files(&self, v: &[PathBuf]) {
        let u: Vec<String> = v
            .iter()
            .map(|p| format!("file://{}", quote(&p.to_string_lossy())))
            .collect();
        self.own(vec![
            (
                self.a[7],
                u.iter()
                    .map(|x| format!("{x}\r\n"))
                    .collect::<String>()
                    .into_bytes(),
            ),
            (self.a[10], format!("copy\n{}", u.join("\n")).into_bytes()),
            (
                self.a[3],
                v.iter()
                    .map(|p| p.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .into_bytes(),
            ),
        ])
    }
    /// 相手から届いた物を、窓に出す
    fn tell(&self, t: Tell, end: &Sender<String>) {
        match t {
            Tell::Size(w, h, n) => {
                {
                    let mut g = self.cv.lock().unwrap();
                    *self.film.lock().unwrap() = (None, false, 0);
                    *g = Some(Canvas::new(w, h));
                }
                {
                    let mut g = self.note.lock().unwrap();
                    if !n.is_empty() {
                        g.0 = n
                    }
                    g.1.clear()
                }
                self.title();
                self.all()
            }
            Tell::Shift(m) => {
                if let Some(c) = &mut *self.cv.lock().unwrap() {
                    self.settle(c);
                    for m in m {
                        if let Some(r) = c.shift(m) {
                            self.paint(c, r)
                        }
                    }
                }
            }
            Tell::Tiles(_, v) => {
                let d = eye::open(&v);
                if let Some(c) = &mut *self.cv.lock().unwrap() {
                    self.settle(c);
                    for (t, d) in v.iter().zip(&d) {
                        if let Some(r) = d.as_ref().and_then(|d| c.put(t, d)) {
                            self.paint(c, r)
                        }
                    }
                }
            }
            Tell::Arrow(a) => self.arrow(&a),
            Tell::Panes(k, v) => {
                *self.scr.lock().unwrap() = (k, v.len());
                self.title()
            }
            Tell::Say(m) => self.say(&m),
            Tell::Dark(m) => self.note(&m, None),
            Tell::Gave(_) => (),
            Tell::Lost(m) => {
                // 相手はコピーしたので、手元の前の中身は古い。空の物を持っておき、次の Ctrl＋V では相手の中身を貼る
                self.own(vec![(0, vec![])]);
                if !m.is_empty() {
                    self.say(&m)
                }
            }
            Tell::Film(hevc, key, d, ok) => {
                let _ = ok.send(if hevc { 2 } else { self.film(key, &d) });
            }
            Tell::End(m) => {
                let _ = end.send(m);
            }
            Tell::Text(t) => self.text(&t),
            Tell::Sound(v) => {
                let mut g = self.song.lock().unwrap();
                if g.as_ref().is_some_and(|p| !p.play(v)) {
                    *g = song()
                }
            }
            Tell::Image(p) => {
                self.own(vec![(self.a[14], p)]);
                self.say("")
            }
            Tell::Files(v, skip) => {
                self.files(&v);
                self.say(&line::got(v.len(), skip))
            }
        }
    }
}
fn quote(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = vec![];
    let mut i = 0;
    while i < b.len() {
        match (
            b[i],
            s.get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok()),
        ) {
            (b'%', Some(v)) => {
                o.push(v);
                i += 3
            }
            _ => {
                o.push(b[i]);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}
/// X の字の番号 → 字（印字できる物だけ）。キリル文字は昔からの番号（KOI8）で来る
fn glyph(s: u32) -> Option<char> {
    match s {
        0x21..=0x7e | 0xa1..=0xff => char::from_u32(s),
        0x6c0..=0x6ff => "юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ"
            .chars()
            .nth(s as usize - 0x6c0),
        0x6a3 => Some('ё'),
        0x6b3 => Some('Ё'),
        0x20ac => Some('€'),
        0x100_0100..=0x110_ffff => char::from_u32(s - 0x100_0000),
        _ => None,
    }
}
/// X の字の番号 → 相手に送るキーの番号（Windows の並び。日本語の鍵盤）
fn vk(s: u32) -> u16 {
    match s {
        0x61..=0x7a => s as u16 - 32,
        0x41..=0x5a | 0x30..=0x39 | 0x20 => s as u16,
        0xffb0..=0xffb9 => (s - 0xffb0) as u16 + 96,
        0xffbe..=0xffc9 => (s - 0xffbe) as u16 + 112,
        _ => {
            const T: [(u32, u16); 67] = [
                (0xff08, 8),
                (0xff09, 9),
                (0xfe20, 9),
                (0xff0d, 13),
                (0xff8d, 13),
                (0xffe1, 16),
                (0xffe2, 16),
                (0xffe3, 17),
                (0xffe4, 17),
                (0xffe9, 18),
                (0xffea, 18),
                (0xffe7, 18),
                (0xffe8, 18),
                (0xff13, 19),
                (0xffe5, 20),
                (0xff30, 20),
                (0xff1b, 27),
                (0xff55, 33),
                (0xff56, 34),
                (0xff57, 35),
                (0xff50, 36),
                (0xff51, 37),
                (0xff52, 38),
                (0xff53, 39),
                (0xff54, 40),
                (0xff9a, 33),
                (0xff9b, 34),
                (0xff9c, 35),
                (0xff95, 36),
                (0xff96, 37),
                (0xff97, 38),
                (0xff98, 39),
                (0xff99, 40),
                (0xff9e, 45),
                (0xff9f, 46),
                (0xff61, 44),
                (0xff63, 45),
                (0xffff, 46),
                (0xffeb, 91),
                (0xffec, 92),
                (0xff67, 93),
                (0xffaa, 106),
                (0xffab, 107),
                (0xffad, 109),
                (0xffae, 110),
                (0xffaf, 111),
                (0x3a, 186),
                (0x3b, 187),
                (0x2c, 188),
                (0x2d, 189),
                (0x2e, 190),
                (0x2f, 191),
                (0x40, 192),
                (0x5b, 219),
                (0x5c, 220),
                (0xa5, 220),
                (0x5d, 221),
                (0x5e, 222),
                (0x5f, 226),
                (0xff2a, 25),
                (0xff28, 25),
                (0xff21, 25),
                (0xff23, 28),
                (0xff22, 29),
                (0xff27, 242),
                (0xff26, 242),
                (0xff25, 242),
            ];
            T.iter().find(|x| x.0 == s).map_or(0, |x| x.1)
        }
    }
}
/// つないで、窓を出す
fn open(name: &str) -> Result<(X, Ear, Later, Keys), E> {
    let (mut o, b) = link()?;
    let mut ear = Ear {
        s: o.try_clone()?,
        b: vec![],
    };
    let mut later = Later::new();
    let (base, vn, max) = (g4(&b, 4), g2(&b, 16), g2(&b, 18) * 4);
    let scr = 32 + vn.div_ceil(4) * 4 + b[21] as usize * 8;
    let (root, sw, sh) = (g4(&b, scr), g2(&b, scr + 20), g2(&b, scr + 22));
    let visual = true_color(&b, scr)
        .ok_or("この机の色の数には対応していません（24 ビットの色が要ります）")?;
    let a = atoms(&mut o, &mut ear, &mut later, &NAMES)?;
    o.write_all(&ask(98, 0, &[12], b"BIG-REQUESTS"))?;
    let q = ear.reply(&mut later)?;
    let mut big = max;
    if q[8] == 1 {
        o.write_all(&ask(q[9], 0, &[], &[]))?;
        big = (g4(&ear.reply(&mut later)?, 8) as usize).min(16 << 20) * 4
    }
    let keys = Keys::ask(&mut o, &mut ear, &mut later, &b)?;
    let pen = pen(&mut o, &mut ear, &mut later)?;
    let (w, h) = ((sw * 3 / 4).min(1600), (sh * 3 / 4).min(1000));
    let (win, gc) = (base, base + 1);
    let x = X {
        out: Mutex::new(o),
        win,
        gc,
        root,
        depth: 24,
        max,
        a,
        big,
        size: Mutex::new((w, h)),
        cv: Mutex::new(None),
        film: Default::default(),
        mine: Mutex::new(vec![]),
        note: Mutex::new((name.into(), "つないでいます".into(), None)),
        scr: Mutex::new((0, 0)),
        last: AtomicU32::new(0),
        dead: AtomicBool::new(false),
        song: Mutex::new(None),
        pen,
        shape: AtomicU32::new(0),
    };
    let at = [sw.saturating_sub(w) / 2, sh.saturating_sub(h) / 2, w, h];
    x.put(&window(win, base + 7, root, visual, at, 0, 0x62804f));
    x.put(&ask(55, 0, &[gc, win, 0], &[]));
    x.prop(win, a[0], 4, 32, &a[1].to_le_bytes());
    x.prop(win, 67, 31, 8, b"tsh\0tsh\0");
    x.prop(win, a[13], 6, 32, &std::process::id().to_le_bytes());
    x.title();
    if let Some(d) = badge() {
        x.prop(win, a[15], 6, 32, &d)
    }
    x.put(&ask(8, 0, &[win], &[]));
    Ok((x, ear, later, keys))
}
pub fn run(dir: &Path, name: &str) -> Result<i32, E> {
    let (name, at, p) = crate::find(crate::views(dir)?, name)?;
    let (s, se) = crate::dial(dir, &at, &p)?;
    let (x, ear, later, keys) = open(&name)?;
    let x = Arc::new(x);
    let (tx, end) = channel::<String>();
    let y = x.clone();
    let can = CAN | if uncircuit::ready() { CAN_H264 } else { 0 };
    let l = line::start(s, se, can, move |t| y.tell(t, &tx)).ok_or("始められません")?;
    let mut v = View {
        x,
        l,
        jp: keys.jp(),
        keys,
        ear,
        later,
        down: vec![],
        held: [false; 3],
        at: (usize::MAX, 0),
        wait: None,
        part: None,
    };
    let why = v.watch(&end);
    v.free();
    v.l.close();
    match why {
        Some(m) => Err(m.into()),
        None => Ok(0),
    }
}
/// 窓の絵（_NET_WM_ICON の形。幅・高さ・ARGB）
pub fn badge() -> Option<Vec<u8>> {
    let (w, h, p) = tsunagu_net::png::decode(include_bytes!("../../tsh.png"))?;
    Some(
        [w as u32, h as u32]
            .into_iter()
            .chain(
                p.chunks(4)
                    .map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]])),
            )
            .flat_map(u32::to_le_bytes)
            .collect(),
    )
}
/// RENDER があれば、その番号と、すけ具合の付いた 32 ビットの色の並び
fn pen(o: &mut UnixStream, ear: &mut Ear, later: &mut Later) -> Result<Option<(u8, u32)>, E> {
    o.write_all(&ask(98, 0, &[6], b"RENDER"))?;
    let q = ear.reply(later)?;
    if q[8] != 1 {
        return Ok(None);
    }
    o.write_all(&ask(q[9], 0, &[0, 11], &[]))?;
    let v = ear.reply(later)?;
    if (g4(&v, 8), g4(&v, 12)) < (0, 5) {
        return Ok(None);
    }
    o.write_all(&ask(q[9], 1, &[], &[]))?;
    let f = ear.reply(later)?;
    Ok(f[32..]
        .chunks_exact(28)
        .take(g4(&f, 8) as usize)
        .find(|c| {
            c[4] == 1
                && c[5] == 32
                && [8, 10, 12, 14, 16, 18, 20, 22].map(|i| g2(c, i))
                    == [16, 255, 8, 255, 0, 255, 24, 255]
        })
        .map(|c| (q[9], g4(c, 0))))
}
/// 動画を開けなかったわけ（試験用）
fn note(e: &str) {
    use std::io::Write;
    if let Some(mut f) = std::env::var_os("TSH_NOTE").and_then(|p| {
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(p)
            .ok()
    }) {
        let _ = writeln!(f, "{e}");
    }
}
fn song() -> Option<Player> {
    Player::new(std::env::var("TSH_SOUND_TO").ok().as_deref()).ok()
}
/// down の、相手に送らない印（手元の近道に使ったキー）
const EATEN: u16 = 0;
struct View {
    x: Arc<X>,
    l: Line,
    keys: Keys,
    ear: Ear,
    later: Later,
    down: Vec<(u8, u16)>,
    held: [bool; 3],
    at: (usize, usize),
    /// 手元のクリップボードを取り寄せている間（終わったら相手に入れて貼る）
    wait: Option<(Instant, bool)>,
    /// 小分けで届いている途中の物（形・中身）
    part: Option<(u32, Vec<u8>)>,
    /// 手元の鍵盤が日本語の並びか。違えば、記号などは「どのキーか」でなく字で送る（相手の並びに左右されない）
    jp: bool,
}
impl View {
    /// 窓が閉じるまで、知らせを見続ける。相手の都合で終わったときは、わけを返す
    fn watch(&mut self, end: &Receiver<String>) -> Option<String> {
        let mut beat = Instant::now();
        loop {
            if let Ok(m) = end.try_recv() {
                return Some(m);
            }
            if self.x.dead.load(SeqCst) {
                return None;
            }
            if beat.elapsed() > Duration::from_secs(1) {
                beat = Instant::now();
                self.tick()
            }
            let e = match self.later.pop_front() {
                Some(e) => e,
                None => match self.ear.next(Duration::from_millis(200)) {
                    Ok(Some(e)) => e,
                    Ok(None) => continue,
                    Err(_) => return None,
                },
            };
            if self.event(&e) {
                return None;
            }
        }
    }
    /// 1 秒ごと: 古い知らせを消す。取り寄せた物が届かなければ、あきらめて相手の中身を貼る
    fn tick(&mut self) {
        let old = self
            .x
            .note
            .lock()
            .unwrap()
            .2
            .is_some_and(|t| t < Instant::now());
        if old {
            self.x.note("", None)
        }
        if self
            .wait
            .is_some_and(|w| w.0.elapsed() > Duration::from_secs(2))
        {
            self.wait = None;
            self.part = None;
            self.l.paste()
        }
    }
    /// true なら窓を閉じる
    fn event(&mut self, e: &[u8]) -> bool {
        let a = self.x.a;
        match e[0] & 127 {
            3 => {
                if !self.held_on(e) {
                    self.key(e, false);
                }
            }
            2 => {
                self.x.last.store(g4(e, 4), SeqCst);
                return self.key(e, true);
            }
            4 | 5 => {
                self.x.last.store(g4(e, 4), SeqCst);
                self.button(e)
            }
            6 => {
                while self.later.front().is_some_and(|n| n[0] & 127 == 6) {
                    self.later.pop_front();
                }
                self.point(e)
            }
            10 => self.free(),
            12 if g2(e, 16) == 0 => self.x.all(),
            22 => {
                let n = (g2(e, 20), g2(e, 22));
                let was = std::mem::replace(&mut *self.x.size.lock().unwrap(), n);
                if was != n {
                    self.x.all()
                }
            }
            33 => return g4(e, 12) == a[1],
            17 => return true,
            29 => self.x.mine.lock().unwrap().clear(),
            28 if g4(e, 8) == a[6] && e[16] == 0 && self.part.is_some() => {
                self.x
                    .put(&ask(20, 1, &[self.x.win, a[6], 0, 0, 1 << 24], &[]))
            }
            30 => self.serve(e),
            31 => self.fetch(e),
            1 => self.got(e),
            _ => (),
        }
        false
    }
    /// 押しっぱなしのくり返しか。「離す・押す」の組で来るので、すぐ続く「押す」があれば、離していない
    fn held_on(&mut self, e: &[u8]) -> bool {
        if self.later.is_empty() {
            if let Ok(Some(n)) = self.ear.next(Duration::from_millis(1)) {
                self.later.push_back(n)
            }
        }
        self.later
            .front()
            .is_some_and(|n| n[0] & 127 == 2 && n[1] == e[1] && n[4..8] == e[4..8])
    }
    fn tip(&mut self, m: &str) {
        self.x.say(m)
    }
    fn free(&mut self) {
        for (_, k) in std::mem::take(&mut self.down) {
            if k != EATEN {
                self.l.key(k, false)
            }
        }
        for i in 0..3 {
            if std::mem::take(&mut self.held[i]) {
                self.l.button(i as u8, false)
            }
        }
    }
    /// true なら窓を閉じる
    fn key(&mut self, e: &[u8], d: bool) -> bool {
        let (c, st) = (e[1], g2(e, 28));
        if !d {
            if let Some(i) = self.down.iter().position(|x| x.0 == c) {
                let k = self.down.remove(i).1;
                if k != EATEN {
                    self.l.key(k, false)
                }
            }
            return false;
        }
        if self.down.contains(&(c, EATEN)) {
            return false; // 近道のキーを押し続けている
        }
        let (a, b) = (self.keys.sym(c, 0), self.keys.sym(c, 1));
        let k = vk(if st & 16 != 0 && matches!(b, 0xffae | 0xffb0..=0xffb9) {
            b
        } else {
            a
        });
        let (ctrl, alt) = (st & 4 != 0, st & 8 != 0);
        let gr = st & 0x80 != 0;
        let s = match (gr, st & 1 != 0) {
            (true, up) => {
                let g = self.keys.sym(c, 4 + up as usize);
                if g != 0 {
                    g
                } else {
                    self.keys.sym(c, 2 + up as usize)
                }
            }
            (_, true) if b != 0 => b,
            _ => a,
        };
        let plain = matches!(a, 0x61..=0x7a | 0x20) && !gr || matches!(s, 0x30..=0x39);
        if !ctrl && (!alt || gr) && (k == 0 || !self.jp && !plain) {
            if let Some(t) = glyph(s) {
                self.l.text(&t.to_string());
                return false;
            }
        }
        if k == 0 {
            if glyph(s).is_some() || s == 0xfe03 {
                return false;
            }
            self.tip("このキーは送れません");
            return false;
        }
        if ctrl && alt && k == 13 {
            self.free();
            self.down.push((c, EATEN));
            let mut m = vec![33, 32, 0, 0];
            for v in [self.x.win, self.x.a[8], 2, self.x.a[9], 0, 1, 0] {
                m.extend(v.to_le_bytes())
            }
            self.x.put(&ask(25, 0, &[self.x.root, 0x18_0000], &m));
            return false;
        }
        if ctrl && alt {
            let n = self.x.scr.lock().unwrap().1;
            if let Some(k) = line::which(k, n) {
                self.free();
                self.down.push((c, EATEN));
                self.l.pick(k);
                return false;
            }
        }
        if ctrl && alt && k == 77 {
            self.free();
            self.down.push((c, EATEN));
            let mut g = self.x.song.lock().unwrap();
            let on = g.is_none();
            *g = if on { song() } else { None };
            let ok = g.is_some();
            drop(g);
            self.l.can(CAN_WAVE, ok);
            self.tip(if ok {
                "音を鳴らします（Ctrl＋Alt＋M で止める）"
            } else if on {
                "この机では音を鳴らせません"
            } else {
                "音を止めました"
            });
            return false;
        }
        if ctrl
            && !alt
            && k == 86
            && !self.down.iter().any(|x| x.0 == c)
            && self.x.mine.lock().unwrap().is_empty()
        {
            if self.wait.is_none() {
                self.wait = Some((Instant::now(), false));
                self.x.put(&ask(
                    24,
                    0,
                    &[self.x.win, self.x.a[4], self.x.a[5], self.x.a[6], g4(e, 4)],
                    &[],
                ))
            }
            return false;
        } // 手元でコピーした物があれば、先に渡してから貼る
        if ctrl && !alt && matches!(k, 67 | 88) && !self.down.iter().any(|x| x.0 == c) {
            let (go, on) = channel();
            if self.l.job.send(Job::Copy(go)).is_ok() {
                let _ = on.recv_timeout(Duration::from_millis(300));
            }
        }
        if !self.down.iter().any(|x| x.0 == c) {
            self.down.push((c, k))
        }
        self.l.key(k, true);
        false
    }
    fn spot(&self, e: &[u8]) -> Option<(usize, usize)> {
        let (w, h) = self.x.cv.lock().ok()?.as_ref().map(|c| (c.w, c.h))?;
        let p = self.x.place(w, h);
        let f = |v: usize, lo: usize, n: usize, m: usize| {
            let v = v as u16 as i16 as i64 - lo as i64;
            (v * m as i64 / n.max(1) as i64).clamp(0, m as i64 - 1) as usize
        };
        Some((f(g2(e, 24), p.x, p.w, w), f(g2(e, 26), p.y, p.h, h)))
    }
    fn point(&mut self, e: &[u8]) {
        if let Some(p) = self.spot(e) {
            if p != self.at {
                self.at = p;
                self.l.mouse(p.0 as u16, p.1 as u16)
            }
        }
    }
    fn button(&mut self, e: &[u8]) {
        let d = e[0] & 127 == 4;
        if d {
            self.at = (usize::MAX, 0) // 画面を切り替えたあとは、同じ場所でも相手の矢印は前の画面にいる。必ず伝えてから押す
        }
        self.point(e);
        match e[1] {
            b @ 1..=3 => {
                let i = [0, 2, 1][b as usize - 1];
                if self.held[i] != d {
                    self.held[i] = d;
                    self.l.button(i as u8, d)
                }
            }
            4 if d => self.l.wheel(0, 120),
            5 if d => self.l.wheel(0, -120),
            6 if d => self.l.wheel(-120, 0),
            7 if d => self.l.wheel(120, 0),
            _ => (),
        }
    }
    /// ほかのソフトが、こちらの物を貼ろうとしている
    fn serve(&mut self, e: &[u8]) {
        let (who, sel, t, p) = (g4(e, 12), g4(e, 16), g4(e, 20), g4(e, 24));
        let p = if p == 0 { t } else { p };
        let m = self.x.mine.lock().unwrap().clone();
        let ok = if t == self.x.a[5] {
            let l: Vec<u8> = m
                .iter()
                .map(|x| x.0)
                .filter(|k| *k != 0)
                .chain([t])
                .flat_map(|v| v.to_le_bytes())
                .collect();
            self.x.prop(who, p, 4, 32, &l);
            true
        } else if let Some(d) = m
            .iter()
            .find(|x| x.0 == t)
            .filter(|d| d.1.len() < self.x.big - 64)
        {
            self.x.prop(who, p, t, 8, &d.1);
            true
        } else {
            false
        };
        let mut n = vec![31, 0, 0, 0];
        for v in [g4(e, 4), who, sel, t, if ok { p } else { 0 }, 0, 0] {
            n.extend(v.to_le_bytes())
        }
        self.x.put(&ask(25, 0, &[who, 0], &n))
    }
    /// 取り寄せた物が届いた知らせ。読み出しを頼む
    fn fetch(&mut self, e: &[u8]) {
        if self.wait.is_none() {
            return;
        }
        if g4(e, 20) == 0 {
            self.wait = None;
            return self.l.paste();
        }
        self.x
            .put(&ask(20, 1, &[self.x.win, self.x.a[6], 0, 0, 1 << 24], &[]))
    }
    fn got(&mut self, e: &[u8]) {
        let Some((t, asked)) = self.wait else { return };
        let a = self.x.a;
        let (ty, n) = (g4(e, 8), g4(e, 16) as usize);
        let d = &e[32..(32 + n * (e[1] as usize / 8)).min(e.len())];
        if !asked {
            let l: Vec<u32> = d.chunks_exact(4).map(|c| g4(c, 0)).collect();
            let Some(k) = [a[7], a[3], a[11], a[14]]
                .into_iter()
                .find(|k| l.contains(k))
            else {
                self.wait = None;
                return self.l.paste();
            };
            self.wait = Some((t, true));
            return self.x.put(&ask(
                24,
                0,
                &[self.x.win, a[4], k, a[6], self.x.last.load(SeqCst)],
                &[],
            ));
        }
        if ty == a[12] {
            self.part = Some((0, vec![]));
            self.wait = Some((Instant::now() + Duration::from_secs(20), true));
            return;
        } // 大きい物は小分けで来る。空が来たら終わり
        let (ty, d) = match &mut self.part {
            Some(p) if !d.is_empty() => {
                p.0 = ty;
                p.1.extend_from_slice(d);
                if p.1.len() > 48 << 20 {
                    self.part = None;
                    self.wait = None;
                    self.tip("大きすぎて貼れません")
                }
                return;
            }
            Some(_) => self.part.take().unwrap(),
            None => (ty, d.to_vec()),
        };
        let d = &d[..];
        self.wait = None;
        if ty == a[14] {
            let _ = self.l.job.send(Job::Image(d.to_vec()));
            return;
        }
        let s = String::from_utf8_lossy(d).into_owned();
        if ty == a[7] || s.starts_with("file:///") {
            let v: Vec<PathBuf> = s
                .lines()
                .filter_map(|l| l.trim().strip_prefix("file://"))
                .map(|p| PathBuf::from(unquote(p)))
                .collect();
            let _ = self.l.job.send(Job::Files(v, true));
            return;
        }
        if s.len() > CLIP {
            return self.tip("長すぎて貼れません");
        }
        let _ = self.l.job.send(Job::Text(s));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_and_names() {
        assert_eq!(
            [
                vk(0x61),
                vk(0x31),
                vk(0xff0d),
                vk(0x3b),
                vk(0xffbe),
                vk(0xffb5),
                vk(0x1234)
            ],
            [65, 49, 13, 187, 112, 101, 0]
        );
        for s in ["日本 語#1%.txt", "a/b-c_d.~", "%", "%zz"] {
            assert_eq!(unquote(&quote(s)), s)
        }
        assert_eq!(unquote("%zz%4"), "%zz%4");
        assert_eq!(
            [
                glyph(0x27),
                glyph(0xe9),
                glyph(0x6c1),
                glyph(0x6ff),
                glyph(0x100_20ac),
                glyph(0xff0d),
                glyph(0x20)
            ],
            [
                Some('\''),
                Some('é'),
                Some('а'),
                Some('Ъ'),
                Some('€'),
                None,
                None
            ]
        )
    }
}
