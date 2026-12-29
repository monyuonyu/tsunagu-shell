//! Windows の窓。相手の一覧・登録・相手の画面。絵は GDI+ でほどき、文字と日本語入力は手元の Windows に任せる
mod add;
mod art;
mod list;
mod msg;
mod view;
use crate::{
    line::{self, Job, Line, Tell},
    song::Player,
    E,
};
use add::*;
use art::*;
use list::*;
use msg::*;
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::{
        atomic::{AtomicIsize, Ordering::*},
        mpsc::channel,
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};
use tsunagu_host::{
    board::{self, Got},
    unfilm::{self, Dec},
};
use tsunagu_net::{book::*, Arrow, ALL, CAN_CURSOR, CAN_GOT, CAN_ROUGH, CAN_SHIFT, CAN_WAVE, CLIP};
use view::*;
const CAN: u8 = CAN_CURSOR | CAN_SHIFT | CAN_ROUGH | CAN_GOT;
type Song = Arc<Mutex<Option<Player>>>;
type H = isize;
type P = *mut c_void;
type F = unsafe extern "system" fn(H, u32, usize, isize) -> isize;
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rc {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}
#[repr(C)]
struct Msg {
    h: H,
    m: u32,
    w: usize,
    l: isize,
    t: u32,
    x: i32,
    y: i32,
    p: u32,
}
#[repr(C)]
struct Ps {
    dc: H,
    er: i32,
    rc: Rc,
    a: i32,
    b: i32,
    rs: [u8; 32],
}
#[repr(C)]
struct Wc {
    st: u32,
    f: F,
    ce: i32,
    we: i32,
    inst: H,
    icon: H,
    cur: H,
    br: H,
    menu: *const u16,
    name: *const u16,
}
#[repr(C)]
struct Bih {
    sz: u32,
    w: i32,
    h: i32,
    pl: u16,
    bc: u16,
    cp: u32,
    si: u32,
    x: i32,
    y: i32,
    cu: u32,
    ci: u32,
    pal: u32,
}
#[repr(C)]
struct Wp {
    len: u32,
    fl: u32,
    show: u32,
    min: [i32; 2],
    max: [i32; 2],
    rc: Rc,
}
#[repr(C)]
struct Mi {
    sz: u32,
    mon: Rc,
    work: Rc,
    fl: u32,
}
#[repr(C)]
struct Tm {
    sz: u32,
    fl: u32,
    h: H,
    t: u32,
}
#[repr(C)]
struct Ofn {
    sz: u32,
    own: H,
    inst: H,
    filter: *const u16,
    a: usize,
    b: u32,
    c: u32,
    file: *mut u16,
    max: u32,
    t: usize,
    tm: u32,
    dir: usize,
    title: *const u16,
    fl: u32,
    off: u16,
    ext: u16,
    d: usize,
    e: usize,
    f: usize,
    g: usize,
    h: usize,
    i: u32,
    j: u32,
}
#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const Wc) -> u16;
    fn CreateWindowExW(
        e: u32,
        c: *const u16,
        t: *const u16,
        s: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        p: H,
        m: H,
        i: H,
        a: P,
    ) -> H;
    fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut Msg, h: H, a: u32, b: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn IsDialogMessageW(h: H, m: *const Msg) -> i32;
    fn PostQuitMessage(c: i32);
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn SendMessageW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn BeginPaint(h: H, p: *mut Ps) -> H;
    fn EndPaint(h: H, p: *const Ps) -> i32;
    fn FillRect(d: H, r: *const Rc, b: H) -> i32;
    fn GetClientRect(h: H, r: *mut Rc) -> i32;
    fn DrawTextW(d: H, t: *const u16, n: i32, r: *mut Rc, f: u32) -> i32;
    fn LoadIconW(i: H, n: usize) -> H;
    fn LoadCursorW(i: H, n: usize) -> H;
    fn ShowWindow(h: H, c: i32) -> i32;
    fn DestroyWindow(h: H) -> i32;
    fn InvalidateRect(h: H, r: *const Rc, e: i32) -> i32;
    fn SetCapture(h: H) -> H;
    fn ReleaseCapture() -> i32;
    fn GetKeyState(k: i32) -> i16;
    fn SetTimer(h: H, i: usize, t: u32, f: usize) -> usize;
    fn KillTimer(h: H, i: usize) -> i32;
    fn SetFocus(h: H) -> H;
    fn SetForegroundWindow(h: H) -> i32;
    fn SetWindowTextW(h: H, t: *const u16) -> i32;
    fn GetWindowTextW(h: H, t: *mut u16, n: i32) -> i32;
    fn MessageBoxW(h: H, t: *const u16, c: *const u16, f: u32) -> i32;
    fn GetSystemMenu(h: H, r: i32) -> H;
    fn AppendMenuW(m: H, f: u32, i: usize, t: *const u16) -> i32;
    fn GetDpiForSystem() -> u32;
    fn GetWindowLongPtrW(h: H, i: i32) -> isize;
    fn SetWindowLongPtrW(h: H, i: i32, v: isize) -> isize;
    fn SetWindowPos(h: H, a: H, x: i32, y: i32, w: i32, he: i32, f: u32) -> i32;
    fn GetWindowPlacement(h: H, p: *mut Wp) -> i32;
    fn SetWindowPlacement(h: H, p: *const Wp) -> i32;
    fn MonitorFromWindow(h: H, f: u32) -> H;
    fn GetMonitorInfoW(m: H, i: *mut Mi) -> i32;
    fn AdjustWindowRectExForDpi(r: *mut Rc, s: u32, m: i32, e: u32, d: u32) -> i32;
    fn GetDpiForWindow(h: H) -> u32;
    fn CreateIconIndirect(i: *const Ii) -> H;
    fn DestroyIcon(i: H) -> i32;
    fn GetProcessWindowStation() -> H;
    fn GetDlgItem(h: H, i: i32) -> H;
    fn GetFocus() -> H;
    fn TrackMouseEvent(t: *mut Tm) -> i32;
    fn SetCursor(c: H) -> H;
    fn CreatePopupMenu() -> H;
    fn TrackPopupMenu(m: H, f: u32, x: i32, y: i32, r: i32, h: H, q: P) -> i32;
    fn DestroyMenu(m: H) -> i32;
    fn ClientToScreen(h: H, p: *mut [i32; 2]) -> i32;
    fn GetUserObjectInformationW(h: H, k: i32, p: *mut u32, n: u32, r: *mut u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(d: H) -> H;
    fn DeleteDC(d: H) -> i32;
    fn CreateDIBSection(d: H, b: *const Bih, u: u32, p: *mut P, s: H, o: u32) -> H;
    fn SelectObject(d: H, o: H) -> H;
    fn DeleteObject(o: H) -> i32;
    fn StretchBlt(
        d: H,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: H,
        a: i32,
        b: i32,
        c: i32,
        e: i32,
        r: u32,
    ) -> i32;
    fn SetStretchBltMode(d: H, m: i32) -> i32;
    fn SetBrushOrgEx(d: H, x: i32, y: i32, p: P) -> i32;
    fn GdiFlush() -> i32;
    fn CreateSolidBrush(c: u32) -> H;
    fn SetTextColor(d: H, c: u32) -> u32;
    fn SetBkMode(d: H, m: i32) -> i32;
    fn CreateFontW(
        h: i32,
        w: i32,
        e: i32,
        o: i32,
        b: i32,
        i: u32,
        u: u32,
        s: u32,
        c: u32,
        p: u32,
        cp: u32,
        q: u32,
        f: u32,
        n: *const u16,
    ) -> H;
    fn CreateCompatibleBitmap(d: H, w: i32, h: i32) -> H;
    fn BitBlt(d: H, x: i32, y: i32, w: i32, h: i32, s: H, a: i32, b: i32, r: u32) -> i32;
    fn SetBkColor(d: H, c: u32) -> u32;
}
#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(t: *mut usize, i: *const [usize; 3], o: P) -> i32;
    fn GdipCreateBitmapFromStream(s: P, b: *mut P) -> i32;
    fn GdipDisposeImage(i: P) -> i32;
    fn GdipCreateFromHDC(d: H, g: *mut P) -> i32;
    fn GdipDeleteGraphics(g: P) -> i32;
    fn GdipDrawImageRectI(g: P, i: P, x: i32, y: i32, w: i32, h: i32) -> i32;
    fn GdipSetInterpolationMode(g: P, m: i32) -> i32;
    fn GdipSetPixelOffsetMode(g: P, m: i32) -> i32;
    fn GdipSetCompositingMode(g: P, m: i32) -> i32;
    fn GdipSetSmoothingMode(g: P, m: i32) -> i32;
    fn GdipCreatePath(m: i32, p: *mut P) -> i32;
    fn GdipDeletePath(p: P) -> i32;
    fn GdipAddPathArcI(p: P, x: i32, y: i32, w: i32, h: i32, a: f32, b: f32) -> i32;
    fn GdipClosePathFigure(p: P) -> i32;
    fn GdipFillPath(g: P, b: P, p: P) -> i32;
    fn GdipDrawPath(g: P, n: P, p: P) -> i32;
    fn GdipCreateSolidFill(c: u32, b: *mut P) -> i32;
    fn GdipDeleteBrush(b: P) -> i32;
    fn GdipCreatePen1(c: u32, w: f32, u: i32, p: *mut P) -> i32;
    fn GdipDeletePen(p: P) -> i32;
}
#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(h: H, k: u32, v: *const u32, n: u32) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        k: isize,
        s: *const u16,
        v: *const u16,
        f: u32,
        t: P,
        d: *mut u32,
        n: *mut u32,
    ) -> i32;
}
#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(o: *mut Ofn) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn DragAcceptFiles(h: H, a: i32);
    fn DragFinish(h: H);
}
#[link(name = "shlwapi")]
extern "system" {
    fn SHCreateMemStream(p: *const u8, n: u32) -> P;
}
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// いま扱っている窓の拡大率（96 が等倍）。画面ごとに違うので、窓の知らせを受けるたびに合わせる
static DPI: AtomicIsize = AtomicIsize::new(0);
fn dpi() -> i32 {
    match DPI.load(SeqCst) {
        0 => unsafe { GetDpiForSystem() as i32 },
        n => n as i32,
    }
}
fn dp(n: i32) -> i32 {
    n * dpi() / 96
}
fn scale(h: H) {
    let n = unsafe { GetDpiForWindow(h) };
    if n > 0 {
        DPI.store(n as isize, SeqCst)
    }
}
/// 拡大率の違う画面へ移った。Windows の言う大きさに合わせる
unsafe fn moved(h: H, l: isize) {
    scale(h);
    let r = &*(l as *const Rc);
    SetWindowPos(h, 0, r.l, r.t, r.r - r.l, r.b - r.t, 0x14);
    InvalidateRect(h, null_mut(), 0);
}
#[repr(C)]
struct Ii {
    icon: i32,
    hx: u32,
    hy: u32,
    mask: H,
    color: H,
}
/// 相手の矢印を、手元の矢印にする
fn cursor(a: &Arrow) -> H {
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateBitmap(w: i32, h: i32, p: u32, b: u32, d: *const u8) -> H;
    }
    let (ww, hh) = (a.w as i32, a.h as i32);
    if a.px.len() != (ww * hh * 4) as usize {
        return 0;
    }
    unsafe {
        let i = Bih {
            sz: 40,
            w: ww,
            h: -hh,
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
        let mut p = null_mut();
        let color = CreateDIBSection(0, &i, 0, &mut p, 0, 0);
        if color == 0 || p.is_null() {
            return 0;
        }
        let o = std::slice::from_raw_parts_mut(p.cast::<u8>(), a.px.len());
        for (o, p) in o.chunks_exact_mut(4).zip(a.px.chunks_exact(4)) {
            let m = |c: u8| ((c as u32 * p[3] as u32 + 127) / 255) as u8;
            o.copy_from_slice(&[m(p[2]), m(p[1]), m(p[0]), p[3]])
        }
        let none = vec![0u8; (ww as usize).div_ceil(16) * 2 * hh as usize];
        let mask = CreateBitmap(ww, hh, 1, 1, none.as_ptr());
        let c = CreateIconIndirect(&Ii {
            icon: 0,
            hx: a.hx as u32,
            hy: a.hy as u32,
            mask,
            color,
        });
        DeleteObject(mask);
        DeleteObject(color);
        c
    }
}
/// 人の見ている画面があるか（SSH や tsh の中・予定から起こされたときは無い）
pub fn seat() -> bool {
    unsafe {
        let mut f = [0u32; 3];
        let mut n = 0;
        GetUserObjectInformationW(GetProcessWindowStation(), 1, f.as_mut_ptr(), 12, &mut n) != 0
            && f[2] & 1 == 1
    }
}
static DIR: OnceLock<PathBuf> = OnceLock::new();
static LIST: AtomicIsize = AtomicIsize::new(0);
static ADD: AtomicIsize = AtomicIsize::new(0);
fn dir() -> &'static Path {
    DIR.get().unwrap()
}
fn class(n: &str, f: F) {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(n: *const u16) -> H;
    }
    unsafe {
        let c = w(n);
        let i = GetModuleHandleW(null_mut());
        RegisterClassW(&Wc {
            st: 3,
            f,
            ce: 0,
            we: 0,
            inst: i,
            icon: LoadIconW(i, 1),
            cur: LoadCursorW(0, 32512),
            br: 0,
            menu: null_mut(),
            name: c.as_ptr(),
        });
    }
}

fn dress(h: H) {
    let l = look();
    unsafe {
        for (k, v) in [
            (20, l.dark as u32),
            (35, bgr(l.bg)),
            (36, bgr(l.ink)),
            (34, bgr(l.line)),
        ] {
            DwmSetWindowAttribute(h, k, &v, 4);
        }
    }
}
fn at(l: isize) -> (i32, i32) {
    ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32)
}
fn inside(r: Rc, p: (i32, i32)) -> bool {
    p.0 >= r.l && p.0 < r.r && p.1 >= r.t && p.1 < r.b
}
fn redraw(h: H) {
    unsafe {
        InvalidateRect(h, null_mut(), 0);
    }
}
fn leave(h: H) {
    unsafe {
        TrackMouseEvent(&mut Tm {
            sz: size_of::<Tm>() as u32,
            fl: 2,
            h,
            t: 0,
        });
    }
}
fn child(p: H, id: i32) -> H {
    unsafe { GetDlgItem(p, id) }
}
fn words(h: H) -> String {
    let mut b = vec![0u16; 4096];
    let n = unsafe { GetWindowTextW(h, b.as_mut_ptr(), 4096) } as usize;
    String::from_utf16_lossy(&b[..n])
}
fn tell(h: H, m: &str) {
    unsafe {
        MessageBoxW(h, w(m).as_ptr(), w("tsh").as_ptr(), 0x40);
    }
}
fn frame(c: &str, t: &str, st: u32, ww: i32, hh: i32) -> H {
    let mut r = Rc {
        l: 0,
        t: 0,
        r: dp(ww),
        b: dp(hh),
    };
    unsafe {
        DPI.store(0, SeqCst);
        r.r = dp(ww);
        r.b = dp(hh);
        AdjustWindowRectExForDpi(&mut r, st, 0, 0, dpi() as u32);
        let h = CreateWindowExW(
            0,
            w(c).as_ptr(),
            w(t).as_ptr(),
            st,
            i32::MIN,
            0,
            r.r - r.l,
            r.b - r.t,
            0,
            0,
            0,
            null_mut(),
        );
        let was = dpi();
        scale(h);
        if dpi() != was {
            r = Rc {
                l: 0,
                t: 0,
                r: dp(ww),
                b: dp(hh),
            };
            AdjustWindowRectExForDpi(&mut r, st, 0, 0, dpi() as u32);
            SetWindowPos(h, 0, 0, 0, r.r - r.l, r.b - r.t, 0x16);
        }
        dress(h);
        h
    }
}
/// view＝開く相手（無ければ一覧から）
pub fn run(d: &Path, view: Option<&str>) -> Result<i32, E> {
    let _ = DIR.set(d.to_owned());
    unsafe {
        // 窓の糸は STA（ファイルを選ぶ窓と、ほかのプログラムを開く頼みが、そう決まっている）
        #[link(name = "ole32")]
        extern "system" {
            fn CoInitializeEx(p: P, f: u32) -> i32;
        }
        CoInitializeEx(null_mut(), 2);
        let mut t = 0;
        if GdiplusStartup(&mut t, &[1, 0, 0], null_mut()) != 0 {
            return Err("絵の部品を使えません".into());
        }
    }
    class("tsh-list", list);
    class("tsh-add", add);
    class("tsh-view", view_proc);
    let l = frame("tsh-list", "つなぐ", 0x00ce0000, 440, 520);
    LIST.store(l, SeqCst);
    fill();
    unsafe {
        if view.is_none() {
            ShowWindow(l, 5);
            SetForegroundWindow(l);
            SetFocus(l);
        }
        SetTimer(l, 1, 8000, 0);
    }
    if let Some(v) = view {
        open(v)
    }
    unsafe {
        let mut m: Msg = std::mem::zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            let a = ADD.load(SeqCst);
            if a != 0 && IsDialogMessageW(a, &m) != 0 {
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(0)
}
