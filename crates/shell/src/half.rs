//! 書いている途中のファイル。別の名前で書き、そろってから入れ替える。途中で止められても（Ctrl＋C も）、半端な物を残さない
use std::{
    fs::{File, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::Mutex,
};
static NOW: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
/// 新しく作る。中身がそろって権限を付けるまでは、本人だけが読める
pub fn new(p: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let f = o.open(p)?;
    NOW.lock().unwrap().push(p.into());
    Ok(f)
}
/// 済んだ（入れ替えたか、もう消した）
pub fn done(p: &Path) {
    NOW.lock().unwrap().retain(|x| x != p)
}
/// だめだったので消す
pub fn drop(p: &Path) {
    let _ = std::fs::remove_file(p);
    done(p)
}
fn sweep() -> ! {
    // 錠は持ったまま終わる。片づけている間に、次の 1 つが作られないように
    let l = NOW.lock();
    for p in l.iter().flat_map(|l| l.iter()) {
        let _ = std::fs::remove_file(p);
    }
    std::process::exit(130)
}
/// Ctrl＋C などで止められたら、片づけてから終わる（写す命令のときだけ頼む）
#[cfg(unix)]
pub fn watch() {
    use std::{
        io::Read,
        os::fd::IntoRawFd,
        sync::atomic::{AtomicI32, Ordering::SeqCst},
    };
    static TO: AtomicI32 = AtomicI32::new(-1);
    extern "C" {
        fn signal(s: i32, f: extern "C" fn(i32)) -> usize;
        fn write(f: i32, b: *const std::ffi::c_void, n: usize) -> isize;
    }
    // 合図の中では、書くことしかできない
    extern "C" fn on(_: i32) {
        unsafe { write(TO.load(SeqCst), b"x".as_ptr().cast(), 1) };
    }
    let Ok((mut r, w)) = io::pipe() else { return };
    TO.store(std::os::fd::OwnedFd::from(w).into_raw_fd(), SeqCst);
    std::thread::spawn(move || {
        if matches!(r.read(&mut [0]), Ok(1)) {
            sweep()
        }
    });
    for s in [1, 2, 15] {
        unsafe { signal(s, on) };
    }
}
#[cfg(windows)]
pub fn watch() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(f: extern "system" fn(u32) -> i32, add: i32) -> i32;
    }
    // Windows では、別の糸で呼ばれる
    extern "system" fn on(_: u32) -> i32 {
        sweep()
    }
    unsafe { SetConsoleCtrlHandler(on, 1) };
}
