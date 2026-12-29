//! Windows: 画面の取り込み（GDI）、マウスと文字（SendInput）、通知領域の印、登録用の QR。サインインした人の権限で動くときは、昇格した窓・UAC・鍵のかかった画面には触れない（分けて動かす split.rs では触れる）
mod clip;
mod hand;
mod screen;
mod seat;
mod tray;
use crate::{
    desk::Got,
    gpu::{lost, Dup, Enc, Gpu, C},
    Spot,
};
pub use clip::*;
pub use hand::*;
pub use screen::*;
pub use seat::*;
use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::{
        atomic::{AtomicIsize, Ordering::*},
        Mutex, OnceLock,
    },
};
use std::{
    sync::{mpsc::Receiver, Arc},
    time::{Duration, Instant},
};
pub use tray::*;
use tsunagu_net::{place, In, Pane, ALL};
type H = isize;
type P = *mut c_void;
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Mi {
    dx: i32,
    dy: i32,
    data: u32,
    fl: u32,
    t: u32,
    ex: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Ki {
    vk: u16,
    sc: u16,
    fl: u32,
    t: u32,
    ex: usize,
}
#[repr(C)]
pub(crate) union Un {
    m: Mi,
    k: Ki,
}
#[repr(C)]
pub(crate) struct Input {
    ty: u32,
    u: Un,
}
#[repr(C)]
pub(crate) struct Bih {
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
pub(crate) struct Ci {
    sz: u32,
    fl: u32,
    cur: H,
    x: i32,
    y: i32,
}
#[repr(C)]
pub(crate) struct Ii {
    icon: i32,
    hx: u32,
    hy: u32,
    mask: H,
    color: H,
}
#[repr(C)]
pub(crate) struct Wc {
    st: u32,
    f: unsafe extern "system" fn(H, u32, usize, isize) -> isize,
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
pub(crate) struct Msg {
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
#[derive(Default, Clone, Copy)]
pub(crate) struct Rc {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}
#[repr(C)]
pub(crate) struct Ps {
    dc: H,
    er: i32,
    rc: Rc,
    a: i32,
    b: i32,
    rs: [u8; 32],
}
#[repr(C)]
pub(crate) struct Nid {
    sz: u32,
    h: H,
    id: u32,
    fl: u32,
    cb: u32,
    icon: H,
    tip: [u16; 128],
    st: u32,
    sm: u32,
    info: [u16; 256],
    ver: u32,
    title: [u16; 64],
    inf: u32,
    guid: [u8; 16],
    bal: H,
}
#[link(name = "user32")]
extern "system" {
    fn GetDC(h: H) -> H;
    fn OpenInputDesktop(f: u32, i: i32, a: u32) -> H;
    fn SetThreadDesktop(d: H) -> i32;
    fn CloseDesktop(d: H) -> i32;
    fn GetUserObjectInformationW(h: H, k: i32, p: *mut u16, n: u32, r: *mut u32) -> i32;
    fn VkKeyScanW(c: u16) -> i16;
    fn ShowWindow(h: H, c: i32) -> i32;
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn EnumThreadWindows(t: u32, f: unsafe extern "system" fn(H, isize) -> i32, l: isize) -> i32;
    fn ReleaseDC(h: H, d: H) -> i32;
    fn GetSystemMetrics(i: i32) -> i32;
    fn SetProcessDpiAwarenessContext(c: H) -> i32;
    fn SendInput(n: u32, p: *const Input, s: i32) -> u32;
    fn GetCursorInfo(c: *mut Ci) -> i32;
    fn GetIconInfo(i: H, o: *mut Ii) -> i32;
    fn DrawIconEx(d: H, x: i32, y: i32, i: H, w: i32, h: i32, s: u32, b: H, f: u32) -> i32;
    fn MessageBoxW(h: H, t: *const u16, c: *const u16, f: u32) -> i32;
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
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(c: i32);
    fn BeginPaint(h: H, p: *mut Ps) -> H;
    fn EndPaint(h: H, p: *const Ps) -> i32;
    fn FillRect(d: H, r: *const Rc, b: H) -> i32;
    fn GetClientRect(h: H, r: *mut Rc) -> i32;
    fn DrawTextW(d: H, t: *const u16, n: i32, r: *mut Rc, f: u32) -> i32;
    fn LoadIconW(i: H, n: usize) -> H;
    fn LoadCursorW(i: H, n: usize) -> H;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(d: H) -> H;
    fn DeleteDC(d: H) -> i32;
    fn CreateDIBSection(d: H, b: *const Bih, u: u32, p: *mut P, s: H, o: u32) -> H;
    fn SelectObject(d: H, o: H) -> H;
    fn DeleteObject(o: H) -> i32;
    fn GetDIBits(d: H, b: H, s: u32, n: u32, p: *mut u8, i: *mut Bih, u: u32) -> i32;
    fn BitBlt(d: H, x: i32, y: i32, w: i32, h: i32, s: H, a: i32, b: i32, r: u32) -> i32;
    fn GdiFlush() -> i32;
    fn CreateSolidBrush(c: u32) -> H;
}
#[link(name = "kernel32")]
extern "system" {
    fn SetThreadExecutionState(f: u32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn ProcessIdToSessionId(p: u32, s: *mut u32) -> i32;
    fn CloseHandle(h: H) -> i32;
    fn SetProcessMitigationPolicy(k: i32, p: *const u32, n: usize) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(m: u32, d: *const Nid) -> i32;
}
#[link(name = "wtsapi32")]
extern "system" {
    fn WTSQueryUserToken(s: u32, t: *mut H) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn ImpersonateLoggedOnUser(t: H) -> i32;
    fn RevertToSelf() -> i32;
}
#[link(name = "userenv")]
extern "system" {
    fn GetUserProfileDirectoryW(t: H, b: *mut u16, n: *mut u32) -> i32;
}
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// 待ち時間の刻みを 1 ミリ秒にする（そのままだと約 16 ミリ秒。窓の無いプログラムでは、省電力のために無視されるのも止める）
/// 見ている線がある間だけ。無いときは元に戻して、電気を使わない
pub fn brisk(on: bool) {
    static N: Mutex<u32> = Mutex::new(0);
    #[link(name = "winmm")]
    extern "system" {
        fn timeBeginPeriod(n: u32) -> u32;
        fn timeEndPeriod(n: u32) -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> H;
        fn SetProcessInformation(h: H, k: i32, p: *const u32, n: u32) -> i32;
    }
    let mut n = N.lock().unwrap();
    *n = if on { *n + 1 } else { n.saturating_sub(1) };
    unsafe {
        if on && *n == 1 {
            SetProcessInformation(GetCurrentProcess(), 4, [1u32, 5, 0].as_ptr(), 12);
            timeBeginPeriod(1);
        }
        if !on && *n == 0 {
            timeEndPeriod(1);
            SetProcessInformation(GetCurrentProcess(), 4, [1u32, 0, 0].as_ptr(), 12);
        }
    }
}
/// 世界の時刻との差（秒）。zip の日付のため
pub fn zone(_: i64) -> i64 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTimeZoneInformation(p: *mut [u32; 43]) -> u32;
    }
    let mut b = [0u32; 43];
    let k = unsafe { GetTimeZoneInformation(&mut b) };
    -60 * (b[0] as i32 + if k == 2 { b[42] as i32 } else { 0 }) as i64
}
pub fn init() {
    unsafe {
        SetProcessDpiAwarenessContext(-4);
    }
}
/// 自分の権限を減らす（あとから戻せない）。万一乗っ取られても、ほかのプログラムを起こす・命令をその場で作る・よそから部品を読み込む、ができない
/// 「命令をその場で作らない」（2 番）は、GPU のドライバーによっては動かなくなる。分けて動かすとき（split.rs）は、続けて落ちたら手と目だけ外す（--loose）。1 つで動かすときは、かけない
pub fn fence() -> u32 {
    let has = |x: &str| std::env::args().any(|a| a == x);
    let loose = has("--loose") || !(has("--hands") || has("--front") || has("--tray"));
    let mut n = 0;
    for (k, v) in [(13, 1u32), (2, 1), (6, 1), (10, 3)] {
        if loose && k == 2 {
            continue;
        }
        if unsafe { SetProcessMitigationPolicy(k, &v, 4) } != 0 {
            n += 1
        }
    }
    n
}
pub fn home() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA が無い"))
        .join("tsunagu")
}
pub fn name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows".into())
}
pub fn sound(
    end: &std::sync::atomic::AtomicBool,
    aac: bool,
    or: bool,
    out: impl FnMut(u8, Vec<u8>) -> bool,
) {
    crate::sound::run(end, aac, or, out, tell)
}
