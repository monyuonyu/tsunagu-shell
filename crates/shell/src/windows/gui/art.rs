//! 絵の道具。形は GDI+（なめらかな角）、字は GDI。色は Windows の明るい・暗いに合わせる
use super::*;

pub(crate) struct Look {
    pub(crate) bg: u32,
    pub(crate) card: u32,
    pub(crate) hot: u32,
    pub(crate) line: u32,
    pub(crate) ink: u32,
    pub(crate) soft: u32,
    pub(crate) key: u32,
    pub(crate) keyhot: u32,
    pub(crate) onkey: u32,
    pub(crate) tint: u32,
    pub(crate) dark: bool,
}
pub(crate) fn look() -> &'static Look {
    static L: OnceLock<Look> = OnceLock::new();
    L.get_or_init(|| {
        let mut d = 1u32;
        let mut n = 4;
        unsafe {
            RegGetValueW(
                0x8000_0001u32 as i32 as isize,
                w(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
                w("AppsUseLightTheme").as_ptr(),
                0x10,
                null_mut(),
                &mut d,
                &mut n,
            );
        }
        if d == 0 {
            Look {
                bg: 0x202020,
                card: 0x2b2b2b,
                hot: 0x343434,
                line: 0x3d3d3d,
                ink: 0xf4f4f4,
                soft: 0xa8adb3,
                key: 0x5aa2f5,
                keyhot: 0x74b2f8,
                onkey: 0x0b1a2b,
                tint: 0x263a52,
                dark: true,
            }
        } else {
            Look {
                bg: 0xf5f6f8,
                card: 0xffffff,
                hot: 0xf0f5fd,
                line: 0xe2e5e9,
                ink: 0x1c2024,
                soft: 0x636b74,
                key: 0x1f5fbf,
                keyhot: 0x2a6fd4,
                onkey: 0xffffff,
                tint: 0xe6effb,
                dark: false,
            }
        }
    })
}
pub(crate) fn bgr(c: u32) -> u32 {
    (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff
}
pub(crate) fn font(n: i32, b: i32) -> H {
    static L: Mutex<Vec<(i32, i32, i32, H)>> = Mutex::new(Vec::new());
    let mut l = L.lock().unwrap();
    let z = dpi();
    if let Some(x) = l.iter().find(|x| (x.0, x.1, x.2) == (n, b, z)) {
        return x.3;
    }
    let f = unsafe {
        CreateFontW(
            -dp(n),
            0,
            0,
            0,
            if b == 0 { 400 } else { b },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            w(if b == 0 { glyphs() } else { "Yu Gothic UI" }).as_ptr(),
        )
    };
    l.push((n, b, z, f));
    f
}
/// ボタンの絵が入った字。Windows 11 の物が無ければ（Windows 10）、その前の物（使っている絵の番号は同じ）
pub(crate) fn glyphs() -> &'static str {
    static N: OnceLock<bool> = OnceLock::new();
    #[link(name = "gdi32")]
    extern "system" {
        fn GetTextFaceW(d: H, n: i32, p: *mut u16) -> i32;
    }
    const NEW: &str = "Segoe Fluent Icons";
    if *N.get_or_init(|| unsafe {
        let d = CreateCompatibleDC(0);
        let f = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w(NEW).as_ptr());
        let o = SelectObject(d, f);
        let mut b = [0u16; 64];
        let n = GetTextFaceW(d, 64, b.as_mut_ptr()).clamp(1, 64) as usize;
        SelectObject(d, o);
        DeleteObject(f);
        DeleteDC(d);
        String::from_utf16_lossy(&b[..n - 1]) == NEW
    }) {
        NEW
    } else {
        "Segoe MDL2 Assets"
    }
}
pub(crate) struct Art {
    pub(crate) d: H,
    pub(crate) g: P,
}
impl Art {
    pub(crate) fn new(d: H) -> Art {
        let mut g = null_mut();
        unsafe {
            GdipCreateFromHDC(d, &mut g);
            GdipSetSmoothingMode(g, 4);
            SetBkMode(d, 1);
        }
        Art { d, g }
    }
    /// 角の丸い板。色は 0xRRGGBB、a はすけ具合、edge は縁の色
    pub(crate) fn slab(&self, r: Rc, n: i32, c: u32, a: u32, edge: Option<u32>) {
        unsafe {
            let (mut p, mut b) = (null_mut(), null_mut());
            let (ww, hh, k) = (
                r.r - r.l - 1,
                r.b - r.t - 1,
                (n * 2).min(r.r - r.l - 1).min(r.b - r.t - 1).max(1),
            );
            GdipCreatePath(0, &mut p);
            for (x, y, s) in [
                (r.l, r.t, 180.0),
                (r.l + ww - k, r.t, 270.0),
                (r.l + ww - k, r.t + hh - k, 0.0),
                (r.l, r.t + hh - k, 90.0),
            ] {
                GdipAddPathArcI(p, x, y, k, k, s, 90.0);
            }
            GdipClosePathFigure(p);
            GdipCreateSolidFill(a << 24 | c, &mut b);
            GdipFillPath(self.g, b, p);
            GdipDeleteBrush(b);
            if let Some(e) = edge {
                let mut n = null_mut();
                GdipCreatePen1(0xff00_0000 | e, 1.0, 2, &mut n);
                GdipDrawPath(self.g, n, p);
                GdipDeletePen(n);
            }
            GdipDeletePath(p);
            GdiFlush();
        }
    }
    /// f は DrawText の並べ方（0x24＝左・1 行・縦の真ん中、0x25＝真ん中、0x26＝右）
    pub(crate) fn say(&self, r: Rc, t: &str, n: i32, b: i32, c: u32, f: u32) {
        unsafe {
            SelectObject(self.d, font(n, b));
            SetTextColor(self.d, bgr(c));
            let mut r = r;
            DrawTextW(
                self.d,
                w(t).as_ptr(),
                -1,
                &mut r,
                f | 0x800 | if f & 0x20 != 0 { 0x8000 } else { 0x10 },
            );
        }
    }
}
impl Drop for Art {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.g);
        }
    }
}
/// ちらつかないよう、裏で描いてから一度に映す
pub(crate) fn paint(h: H, f: impl FnOnce(&Art, Rc)) {
    unsafe {
        let mut s: Ps = std::mem::zeroed();
        let d = BeginPaint(h, &mut s);
        let mut r = Rc::default();
        GetClientRect(h, &mut r);
        let m = CreateCompatibleDC(d);
        let b = CreateCompatibleBitmap(d, r.r.max(1), r.b.max(1));
        let o = SelectObject(m, b);
        let k = CreateSolidBrush(bgr(look().bg));
        FillRect(m, &r, k);
        DeleteObject(k);
        f(&Art::new(m), r);
        BitBlt(d, 0, 0, r.r, r.b, m, 0, 0, 0x00cc0020);
        SelectObject(m, o);
        DeleteObject(b);
        DeleteDC(m);
        EndPaint(h, &s);
    }
}

/// 押せる物の見た目。main なら目立つ色
pub(crate) fn button(a: &Art, r: Rc, icon: &str, t: &str, main: bool, hot: bool) {
    let l = look();
    a.slab(
        r,
        dp(8),
        if main {
            if hot {
                l.keyhot
            } else {
                l.key
            }
        } else if hot {
            l.hot
        } else {
            l.card
        },
        255,
        (!main).then_some(l.line),
    );
    let c = if main { l.onkey } else { l.ink };
    if icon.is_empty() {
        a.say(r, t, 15, 600, c, 0x25)
    } else {
        let mut m = Rc::default();
        unsafe {
            SelectObject(a.d, font(15, 600));
            DrawTextW(a.d, w(t).as_ptr(), -1, &mut m, 0x420);
        }
        let x = (r.l + r.r - m.r - dp(24)) / 2;
        a.say(
            Rc {
                l: x,
                r: x + dp(22),
                ..r
            },
            icon,
            14,
            0,
            c,
            0x24,
        );
        a.say(Rc { l: x + dp(24), ..r }, t, 15, 600, c, 0x24)
    }
}
