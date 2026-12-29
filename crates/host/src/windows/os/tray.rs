//! 知らせ・はい／いいえ・通知領域の印・登録用の QR の窓
use super::*;

pub(crate) const TITLE: &str = "画面の遠隔操作";

pub fn notice(m: &str) {
    let m = m.to_owned();
    let h = TRAY.load(SeqCst);
    if h == 0 {
        unsafe {
            MessageBoxW(0, w(&m).as_ptr(), w(TITLE).as_ptr(), 0x40);
        }
    } else {
        tray(1, h, None, Some(&m));
    }
}

/// はい・いいえを聞く。ほかの窓より手前に出し、最初は「いいえ」を選んでおく
pub fn confirm(m: &str, ok: impl Fn() -> bool + Send + 'static) -> Option<bool> {
    use std::sync::atomic::AtomicBool;
    unsafe extern "system" fn no(h: H, _: isize) -> i32 {
        PostMessageW(h, 0x111, 7, 0);
        1
    }
    let id = unsafe { GetCurrentThreadId() };
    let (end, gone) = (
        std::sync::Arc::new(AtomicBool::new(false)),
        std::sync::Arc::new(AtomicBool::new(false)),
    );
    let (e, g) = (end.clone(), gone.clone());
    let w8 = std::thread::spawn(move || {
        while !e.load(SeqCst) {
            if !ok() {
                g.store(true, SeqCst);
                unsafe {
                    EnumThreadWindows(id, no, 0);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(200))
        }
    }); // 相手が離れたら「いいえ」にして閉じる
    let y = unsafe {
        MessageBoxW(
            0,
            w(m).as_ptr(),
            w(TITLE).as_ptr(),
            0x4 | 0x20 | 0x100 | 0x10000 | 0x40000,
        ) == 6
    };
    end.store(true, SeqCst);
    let _ = w8.join();
    Some(y && !gone.load(SeqCst))
}
/// 印の窓の種類の名前と、「コピーされているファイルを教えて」の知らせ（clip.rs）
pub(crate) const TRAY_CLASS: &str = "tsunagu";
pub(crate) const FILES_PLEASE: u32 = 0x8002;
/// 通知領域の印。見ている人がいる間は、必ずここに出る
pub(crate) static TRAY: AtomicIsize = AtomicIsize::new(0);
pub(crate) static TIP: Mutex<String> = Mutex::new(String::new());
pub(crate) fn cp(d: &mut [u16], s: &str) {
    let n = d.len() - 1;
    for (a, b) in d.iter_mut().zip(s.encode_utf16().take(n)) {
        *a = b
    }
}
/// この exe に入れてあるアイコン（build.rs の 1 番）
pub(crate) fn mark() -> H {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(n: *const u16) -> H;
    }
    unsafe { LoadIconW(GetModuleHandleW(null_mut()), 1) }
}
pub(crate) fn tray(op: u32, h: H, tip: Option<&str>, info: Option<&str>) -> bool {
    unsafe {
        let mut n: Nid = std::mem::zeroed();
        n.sz = size_of::<Nid>() as u32;
        n.h = h;
        n.id = 1;
        n.fl = 1 | 2;
        n.cb = 0x8001;
        n.icon = mark();
        if let Some(t) = tip {
            n.fl |= 4;
            cp(&mut n.tip, &format!("{TITLE}: {t}"))
        }
        if let Some(t) = info {
            n.fl |= 16;
            cp(&mut n.title, TITLE);
            cp(&mut n.info, t);
            n.inf = 4 | 0x20;
            n.bal = mark()
        }
        Shell_NotifyIconW(op, &n) != 0
    }
}
pub fn status(m: &str) {
    *TIP.lock().unwrap() = m.into();
    let h = TRAY.load(SeqCst);
    if h != 0 {
        let live = m != "待っています";
        tray(1, h, Some(m), live.then_some(m));
    }
}
pub(crate) fn one() -> bool {
    !std::env::args().any(|a| a == "--tray")
}
/// 印を出す。エクスプローラーがまだ起きていないと断られるので、出るまで試す
pub(crate) fn put_tray(h: H) {
    std::thread::spawn(move || {
        for _ in 0..120 {
            let t = TIP.lock().unwrap().clone();
            if tray(0, h, Some(&t), None) {
                return;
            }
            std::thread::sleep(Duration::from_secs(1))
        }
    });
}
/// エクスプローラーが起き直した合図（印は、出し直さないと消えたまま）
pub(crate) fn reborn() -> u32 {
    #[link(name = "user32")]
    extern "system" {
        fn RegisterWindowMessageW(n: *const u16) -> u32;
    }
    static M: OnceLock<u32> = OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w("TaskbarCreated").as_ptr()) })
}
pub(crate) unsafe extern "system" fn proc(h: H, m: u32, a: usize, l: isize) -> isize {
    if m == reborn() && m != 0 {
        put_tray(h);
        return 0;
    }
    match m {
        FILES_PLEASE => answer(h) as isize,
        0x8001 if l & 0xffff == 0x202 || l & 0xffff == 0x205 => {
            let t = format!(
                "{}\n\n{}",
                TIP.lock().map(|t| t.clone()).unwrap_or_default(),
                if one() {
                    "遠隔操作を終わりますか？（次に Windows へ入ると、また始まります）"
                } else {
                    "いま見ている端末を、全部切りますか？"
                }
            );
            if MessageBoxW(h, w(&t).as_ptr(), w(TITLE).as_ptr(), 0x24 | 0x100) == 6 {
                if !one() {
                    crate::split::stop();
                    return 0;
                }
                crate::shut();
                tray(2, h, None, None);
                std::process::exit(0)
            }
            0
        }
        _ => DefWindowProcW(h, m, a, l),
    }
}
pub(crate) fn window(
    class: &str,
    f: unsafe extern "system" fn(H, u32, usize, isize) -> isize,
    ex: u32,
    st: u32,
    x: i32,
    y: i32,
    ww: i32,
    hh: i32,
) -> H {
    unsafe {
        let c = w(class);
        let k = Wc {
            st: 0,
            f,
            ce: 0,
            we: 0,
            inst: 0,
            icon: mark(),
            cur: LoadCursorW(0, 32512),
            br: 6,
            menu: null_mut(),
            name: c.as_ptr(),
        };
        RegisterClassW(&k);
        CreateWindowExW(
            ex,
            c.as_ptr(),
            w(TITLE).as_ptr(),
            st,
            x,
            y,
            ww,
            hh,
            0,
            0,
            0,
            null_mut(),
        )
    }
}
pub(crate) fn pump() {
    unsafe {
        let mut m: Msg = std::mem::zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
}
pub fn run() -> ! {
    let h = window(TRAY_CLASS, proc, 0, 0, 0, 0, 0, 0);
    put_tray(h);
    TRAY.store(h, SeqCst);
    pump();
    std::process::exit(0)
}

pub(crate) static QR: OnceLock<Vec<Vec<bool>>> = OnceLock::new();
pub(crate) unsafe extern "system" fn paint(h: H, m: u32, a: usize, l: isize) -> isize {
    match m {
        0x0f => {
            let mut p: Ps = std::mem::zeroed();
            let d = BeginPaint(h, &mut p);
            let mut r = Rc::default();
            GetClientRect(h, &mut r);
            if let Some(q) = QR.get() {
                let n = q.len() as i32;
                let s = ((r.b - 90).min(r.r) / (n + 8)).max(1);
                let x0 = (r.r - s * n) / 2;
                let k = CreateSolidBrush(0);
                for (y, v) in q.iter().enumerate() {
                    for (x, &b) in v.iter().enumerate() {
                        if b {
                            let (x, y) = (x0 + x as i32 * s, 4 * s + y as i32 * s);
                            FillRect(
                                d,
                                &Rc {
                                    l: x,
                                    t: y,
                                    r: x + s,
                                    b: y + s,
                                },
                                k,
                            );
                        }
                    }
                }
                DeleteObject(k);
                r.t = r.b - 80
            }
            DrawTextW(d, w("携帯のカメラで読み取り、出てきた番号を確かめてください。\n終わるまでこの窓は閉じないでください（10 分・1 台だけ）。").as_ptr(), -1, &mut r, 1 | 16);
            EndPaint(h, &p);
            0
        }
        2 => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, m, a, l),
    }
}
/// コピーしてある 1 行を使う（貼り付ける窓を作らずに済む）
pub fn ask() -> Option<String> {
    let k = match crate::board::take(0) {
        crate::board::Got::Text(k) => Some(k.trim().to_owned()),
        _ => None,
    };
    if !k.as_deref().is_some_and(|k| k.starts_with("tsh1 ")) {
        notice("先に、端末のページに出ている「この端末の鍵」（tsh1 で始まる 1 行）をコピーしてから、もう一度開いてください");
        return None;
    }
    k
}
pub fn give(k: &str) {
    let ok = crate::board::text(0, k);
    notice(&format!(
        "{}\n端末のページの「相手の鍵」に貼り付けてください（見られてもよい鍵です）。\n\n{k}",
        if ok {
            "この機械の鍵をコピーしました。"
        } else {
            "この機械の鍵です。"
        }
    ))
}

pub fn show_code(c: &str, u: &str) -> bool {
    let Some(q) = crate::qr::make(format!("{u}#{c}").as_bytes()) else {
        notice("アドレスが長すぎて QR にできません");
        return true;
    };
    let _ = QR.set(q);
    unsafe {
        let (a, b) = (GetSystemMetrics(0), GetSystemMetrics(1));
        let s = (b * 6 / 10).max(420);
        let h = window(
            "tsunagu-qr",
            paint,
            8,
            0x10c80000,
            (a - s) / 2,
            (b - s - 80) / 2,
            s,
            s + 80,
        );
        ShowWindow(h, 5);
        ShowWindow(h, 5);
    }
    pump();
    true
}
