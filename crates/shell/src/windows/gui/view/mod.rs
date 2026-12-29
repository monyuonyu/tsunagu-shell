//! 相手の画面の窓
use super::*;
mod bar;
mod film;
mod input;
mod paint;
use bar::*;
use film::*;
use input::*;
use paint::*;

/// 相手の絵。DIB なので、点を直接書ける（px）
pub(crate) struct Paper {
    dc: H,
    bmp: H,
    w: i32,
    h: i32,
    px: P,
}
unsafe impl Send for Paper {}
impl Drop for Paper {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bmp);
        }
    }
}
impl Paper {
    fn new(w: i32, h: i32) -> Option<Paper> {
        let i = Bih {
            sz: 40,
            w,
            h: -h, // 上から順
            pl: 1,
            bc: 32,
            cp: 0,
            si: 0,
            x: 0,
            y: 0,
            cu: 0,
            ci: 0,
            pal: 0,
        };
        unsafe {
            let mut px = null_mut();
            let bmp = CreateDIBSection(0, &i, 0, &mut px, 0, 0);
            if bmp == 0 {
                return None;
            }
            let dc = CreateCompatibleDC(0);
            SelectObject(dc, bmp);
            Some(Paper { dc, bmp, w, h, px })
        }
    }
}
/// 線の糸（描く）と窓の糸（写す）で分け合う紙
pub(crate) type Paint = Arc<Mutex<Option<Paper>>>;
pub(crate) struct View {
    /// いま見ている画面と、画面の数
    scr: (u8, usize),
    l: Line,
    name: String,
    title: String,
    p: Paint,
    /// 相手に「押した」と伝えてあるキーとボタン・最後に伝えた矢印の場所
    downs: Vec<u16>,
    held: [bool; 3],
    at: (u16, u16),
    /// 最後に相手と同じになった、手元のクリップボードの番号・いま渡している番号
    known: u32,
    giving: Option<u32>,
    /// 2 回に分かれて来る字の、前半
    high: u16,
    /// 知らせ（5 秒で消える）・相手の画面に入れないわけ（入れるまで消えない）
    note: String,
    dark: Option<String>,
    /// 全画面にする前の、窓の形
    full: Option<(isize, Wp)>,
    /// 帯。None はしまっている。Some は出ていて、中身は矢印が乗っている道具
    bar: Option<Option<usize>>,
    song: Song,
    film: Arc<Mutex<(Option<Dec>, u32)>>,
    /// 相手の矢印（0 なら、ふつうの矢印）
    arrow: H,
}
impl Drop for View {
    fn drop(&mut self) {
        if self.arrow != 0 {
            unsafe {
                SetCursor(LoadCursorW(0, 32512));
                DestroyIcon(self.arrow);
            }
        }
    }
}
/// 線の糸へ渡す、窓の番号と紙
#[derive(Clone)]
pub(crate) struct Win(H, Paint);
unsafe impl Send for Win {}

/// 窓に付けてある View。ほかの窓やメニューを出す呼び出しをまたいで持たないこと（その間にも知らせが来る）
fn view<'a>(h: H) -> Option<&'a mut View> {
    unsafe { (GetWindowLongPtrW(h, -21) as *mut View).as_mut() }
}
/// つながった相手の窓を作る。絵の大きさが届くまでは見せない。films は、この機械で開ける動画の種類
pub(crate) fn show(d: Session1) -> Option<()> {
    let p: Paint = Arc::default();
    unsafe {
        let h = CreateWindowExW(
            0x10,
            w("tsh-view").as_ptr(),
            w(&d.name).as_ptr(),
            0x00cf0000,
            i32::MIN,
            0,
            dp(960),
            dp(600),
            0,
            0,
            0,
            null_mut(),
        );
        if h == 0 {
            return None;
        }
        dress(h);
        let song: Song = Arc::default();
        let film: Arc<Mutex<(Option<Dec>, u32)>> = Arc::default();
        let (win, s2, f2) = (Win(h, p.clone()), song.clone(), film.clone());
        let l = line::start(d.s, d.se, CAN | d.films, move |t| {
            on_tell(&win, &s2, &f2, t)
        });
        let Some(l) = l else {
            DestroyWindow(h);
            return None;
        };
        let v = View {
            scr: (0, 0),
            l,
            name: d.name.clone(),
            title: d.name,
            p,
            downs: vec![],
            held: [false; 3],
            at: (0, 0),
            known: 0,
            giving: None,
            high: 0,
            note: String::new(),
            dark: None,
            full: None,
            bar: None,
            song,
            film,
            arrow: 0,
        };
        SetWindowLongPtrW(h, -21, Box::into_raw(Box::new(v)) as isize);
        DragAcceptFiles(h, 1);
        let m = GetSystemMenu(h, 0);
        AppendMenuW(m, 0x800, 0, null_mut());
        for (i, t) in MENU {
            AppendMenuW(m, 0, i, w(t).as_ptr());
        }
        Some(())
    }
}
/// 題名の左のメニューに足す物（番号は 16 の倍数と決まっている）
const MENU: [(usize, &str); 4] = [
    (0x10, "全画面（Ctrl＋Alt＋Enter で戻る）"),
    (0x20, "Windows キーを送る"),
    (0x30, "Alt＋Tab を送る"),
    (0x40, "音を鳴らす・止める（Ctrl＋Alt＋M）"),
];
/// 線の糸から。絵はここで紙に描き、窓には「変わった」とだけ伝える
fn on_tell(win: &Win, song: &Song, film: &Mutex<(Option<Dec>, u32)>, t: Tell) {
    let h = win.0;
    let post = |m: u32, a: usize, l: isize| unsafe {
        PostMessageW(h, m, a, l);
    };
    let dirty = |x: i32, y: i32, w: i32, t: i32| {
        let two = |a: i32, b: i32| (a as usize & 0xffff) | (b as usize & 0xffff) << 16;
        post(VIEW_DIRTY, two(x, y), two(w, t) as isize)
    };
    match t {
        Tell::Size(a, b, n) => {
            let v = (a as i32, b as i32, n);
            unsafe { SendMessageW(h, VIEW_SIZE, 0, &v as *const _ as isize) };
        }
        Tell::Tiles(_, v) => {
            post(VIEW_LIT, 0, 0);
            if let Some(c) = win.1.lock().ok().as_deref().and_then(|g| g.as_ref()) {
                tiles(c, &v)
            }
            for t in &v {
                dirty(t.0, t.1, t.2, t.3)
            }
        }
        Tell::Shift(v) => {
            if let Some(c) = win.1.lock().ok().as_deref().and_then(|g| g.as_ref()) {
                shift(c, &v)
            }
            for [x, _, to, w, t] in v.iter().map(|m| m.map(i32::from)) {
                dirty(x, to, w, t)
            }
        }
        Tell::Film(hevc, key, d, ok) => {
            let r = frame_of(&win.1, film, hevc, key, &d);
            if r == 0 {
                post(VIEW_LIT, 0, 0);
                post(VIEW_FRAME, 0, 0)
            }
            let _ = ok.send(r);
        }
        Tell::Sound(v) => {
            let Ok(mut g) = song.lock() else { return };
            if g.as_ref().is_some_and(|p| !p.play(v)) {
                *g = Player::new();
                if g.is_none() {
                    post(VIEW_MUTE, 0, 0)
                }
            }
        }
        Tell::Panes(k, v) => post(VIEW_PANES, k as usize, v.len() as isize),
        Tell::Gave(ok) => post(VIEW_GAVE, ok as usize, 0),
        Tell::Arrow(a) => post_box(h, VIEW_ARROW, a),
        Tell::Say(m) => post_box(h, VIEW_SAY, m),
        Tell::Dark(m) => post_box(h, VIEW_DARK, m),
        Tell::End(m) => post_box(h, VIEW_END, m),
        Tell::Lost(m) => post_box(h, VIEW_LOST, m),
        Tell::Text(t) => post_box(h, VIEW_TEXT, t),
        Tell::Image(p) => post_box(h, VIEW_IMAGE, p),
        Tell::Files(v, skip) => post_box(h, VIEW_FILES, (v, skip)),
    }
}
impl View {
    fn size(&self) -> Option<(i32, i32)> {
        self.p.lock().ok()?.as_ref().map(|c| (c.w, c.h))
    }
    /// 知らせを 5 秒出す。空なら消す
    fn tip(&mut self, h: H, m: &str) {
        self.note = m.into();
        unsafe {
            InvalidateRect(h, null_mut(), 0);
            if m.is_empty() {
                KillTimer(h, 1);
            } else {
                SetTimer(h, 1, 5000, 0);
            }
        }
    }
    fn head(&self, h: H) {
        let t = format!("{}{}", self.title, line::seeing(self.scr.0, self.scr.1));
        unsafe { SetWindowTextW(h, w(&t).as_ptr()) };
    }
    /// 絵の大きさが決まった。初めてなら、画面に収まる大きさで窓を見せる
    unsafe fn resize(&mut self, h: H, (x, y, name): &(i32, i32, String)) {
        let first = self.size().is_none();
        if let (Some(p), Ok(mut g)) = (Paper::new(*x, *y), self.p.lock()) {
            *g = Some(p)
        }
        self.title = if *name == self.name {
            name.clone()
        } else {
            format!("{}（{name}）", self.name)
        };
        self.head(h);
        if first {
            let mut i: Mi = std::mem::zeroed();
            i.sz = size_of::<Mi>() as u32;
            GetMonitorInfoW(MonitorFromWindow(h, 2), &mut i);
            let mut r = Rc {
                l: 0,
                t: 0,
                r: *x,
                b: *y,
            };
            AdjustWindowRectExForDpi(&mut r, 0x00cf0000, 0, 0, dpi() as u32);
            let (ew, eh) = (r.r - r.l - x, r.b - r.t - y); // ふちと題名の分
            let (mw, mh) = (
                (i.work.r - i.work.l) * 9 / 10 - ew,
                (i.work.b - i.work.t) * 9 / 10 - eh,
            );
            let k = (mw as f64 / *x as f64).min(mh as f64 / *y as f64).min(1.0);
            let (cw, ch) = ((*x as f64 * k) as i32 + ew, (*y as f64 * k) as i32 + eh);
            let (cx, cy) = (i.work.l + i.work.r - cw, i.work.t + i.work.b - ch);
            SetWindowPos(h, 0, cx / 2, cy / 2, cw, ch, 4);
            ShowWindow(h, 5);
            SetForegroundWindow(h);
        }
        InvalidateRect(h, null_mut(), 0);
    }
    fn set_panes(&mut self, h: H, now: u8, n: usize) {
        let was = std::mem::replace(&mut self.scr, (now, n));
        if was.1 != n {
            self.bar = None;
            if n > 1 {
                self.tip(h, &format!("画面が {n} 枚あります。上の端の帯か、Ctrl＋Alt＋数字で切り替えます（0 で全部）"))
            }
        }
        self.head(h);
        unsafe { InvalidateRect(h, null_mut(), 0) };
    }
    unsafe fn set_arrow(&mut self, h: H, a: &Arrow) {
        #[link(name = "user32")]
        extern "system" {
            fn GetCursorPos(p: *mut [i32; 2]) -> i32;
            fn WindowFromPoint(p: u64) -> H;
        }
        let c = cursor(a);
        if c == 0 {
            return;
        }
        let was = std::mem::replace(&mut self.arrow, c);
        let mut q = [0i32; 2];
        GetCursorPos(&mut q);
        let here = WindowFromPoint(q[0] as u32 as u64 | (q[1] as u32 as u64) << 32) == h;
        if self.bar.is_none() && self.dark.is_none() && here {
            SetCursor(c);
        }
        if was != 0 {
            DestroyIcon(was);
        }
    }
    /// 相手のコピーを手元に入れた（ok）。だめでも、手元の前の中身は古いので、次の Ctrl＋V では送らない
    fn copied(&mut self, h: H, ok: bool, m: &str) {
        self.known = board::seq();
        self.tip(
            h,
            if ok {
                m
            } else {
                "相手のコピーを、手元のクリップボードに入れられませんでした"
            },
        )
    }
}
pub(crate) unsafe extern "system" fn view_proc(h: H, m: u32, a: usize, l: isize) -> isize {
    let Some(v) = view(h) else {
        return DefWindowProcW(h, m, a, l);
    };
    scale(h);
    match m {
        // ── 窓
        0x2e0 if v.full.is_none() => moved(h, l), // 拡大率が変わった
        0x2e0 => (),
        0x0f => v.paint(h),
        0x14 => return 1, // 下地は塗らない（ちらつくので）
        5 => {
            InvalidateRect(h, null_mut(), 0);
        }
        0x20 if l & 0xffff == 1 => {
            let own = v.bar.is_some() || v.arrow == 0 || v.dark.is_some();
            SetCursor(if own { LoadCursorW(0, 32512) } else { v.arrow });
            return 1;
        }
        0x113 => {
            KillTimer(h, 1);
            v.note.clear();
            InvalidateRect(h, null_mut(), 0);
        }
        0x112 => {
            let t = match a & 0xfff0 {
                0x10 => Tool::Full,
                0x20 => Tool::Win,
                0x30 => Tool::Tab,
                0x40 => Tool::Sound,
                0xf100 => return 0, // Alt だけでメニューが開くのを止める
                _ => return DefWindowProcW(h, m, a, l),
            };
            tool(h, t)
        }
        8 => v.free(), // ほかの窓に移った
        0x10 => {
            v.free();
            v.l.close();
            ShowWindow(h, 0);
            post_box(LIST.load(SeqCst), LIST_BACK, String::new());
            DestroyWindow(h);
        }
        0x82 => {
            let p = SetWindowLongPtrW(h, -21, 0) as *mut View;
            let v = Box::from_raw(p);
            v.l.close()
        }
        // ── キー
        0x100 | 0x104 => {
            let k = a as u16;
            if !v.press(h, k, l >> 30 & 1 == 1) && (m == 0x100 || k == 229) {
                return DefWindowProcW(h, m, a, l);
            }
        }
        0x101 | 0x105 => v.key(a as u16, false),
        0x102 => v.letter(a as u16),
        0x106 => (),
        // ── マウス。帯の上なら、相手には送らない（つかんで動かしている間は、帯を出さない）
        0x200..=0x209 if v.held == [false; 3] && v.over_bar(h, at(l), m == 0x200) => {
            leave(h);
            let hot = v.bar.flatten();
            if let (0x202, Some(t)) = (m, hot.and_then(|i| Tool::all(v.scr.1).get(i).copied())) {
                tool(h, t)
            }
        }
        0x2a3 => {
            if v.bar.take().is_some() {
                InvalidateRect(h, null_mut(), 0);
            }
        }
        0x200 => v.point(h, l),
        0x201 | 0x204 | 0x207 => v.button(h, l, ((m - 0x201) / 3) as usize, true),
        0x202 | 0x205 | 0x208 => v.button(h, l, ((m - 0x202) / 3) as usize, false),
        0x20a | 0x20e if v.bar.is_some() => (),
        0x20a => v.l.wheel(0, (a >> 16) as i16),
        0x20e => v.l.wheel((a >> 16) as i16, 0),
        0x233 => {
            let f = board::names(a as H);
            DragFinish(a as H);
            let _ = v.l.job.send(Job::Files(f, false));
        }
        // ── 線から
        VIEW_SIZE => v.resize(h, &*(l as *const _)),
        VIEW_DIRTY => {
            let n = |v: usize, s: u32| (v >> s & 0xffff) as i32;
            v.dirty(h, [n(a, 0), n(a, 16), n(l as usize, 0), n(l as usize, 16)])
        }
        VIEW_FRAME => {
            if let Some((x, y)) = v.size() {
                InvalidateRect(h, &place(h, x, y), 0);
            }
        }
        VIEW_SAY => v.tip(h, &take_box::<String>(l)),
        VIEW_LIT => {
            if v.dark.take().is_some() {
                InvalidateRect(h, null_mut(), 0);
            }
        }
        VIEW_DARK => {
            v.dark = Some(take_box(l));
            ShowWindow(h, 5);
            InvalidateRect(h, null_mut(), 0);
        }
        VIEW_END => {
            let why = format!("{}: {}", v.name, take_box::<String>(l));
            post_box(LIST.load(SeqCst), LIST_BACK, why);
            DestroyWindow(h);
        }
        VIEW_TEXT => {
            let ok = board::text(h, &take_box::<String>(l));
            v.copied(h, ok, "")
        }
        VIEW_FILES => {
            let (f, skip) = take_box::<(Vec<PathBuf>, u16)>(l);
            let ok = board::files(h, &f);
            v.copied(h, ok, &line::got(f.len(), skip))
        }
        VIEW_IMAGE => {
            let ok = board::image(h, &take_box::<Vec<u8>>(l));
            v.copied(h, ok, "画像をコピーしました。手元で Ctrl＋V で貼れます")
        }
        VIEW_LOST => {
            let s = take_box::<String>(l);
            v.known = board::seq();
            if !s.is_empty() {
                v.tip(h, &s)
            }
        }
        VIEW_GAVE => {
            if let (Some(s), 1) = (v.giving.take(), a) {
                v.known = s
            }
        }
        VIEW_MUTE => {
            v.l.can(CAN_WAVE, false);
            v.tip(
                h,
                "音の出口が無くなったので、止めました（Ctrl＋Alt＋M で鳴らし直す）",
            )
        }
        VIEW_PANES => v.set_panes(h, a as u8, l as usize),
        VIEW_ARROW => v.set_arrow(h, &take_box::<Arrow>(l)),
        // ── 試験用
        TEST_BAR => {
            v.bar = match a as i32 {
                n if n < 0 => None,
                n => Some((n as usize).checked_sub(1)),
            };
            InvalidateRect(h, null_mut(), 0);
        }
        TEST_FRAMES => return v.film.lock().map_or(0, |f| f.1 as isize),
        TEST_SOUNDS => {
            let g = v.song.lock();
            return g
                .ok()
                .and_then(|g| g.as_ref().map(|p| p.count(a) as isize))
                .unwrap_or(-1);
        }
        _ => return DefWindowProcW(h, m, a, l),
    }
    0
}
