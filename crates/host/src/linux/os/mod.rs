//! GNOME（Wayland）: 画面・操作・クリップボード・文字を、自作の部品（mutter・flow・ime）だけで扱う。gnome.rs＋gnome.py の置き換え
mod clip;
mod hand;
mod room;
mod screen;
mod talk;
use crate::{
    circuit::{self, Any},
    desk::Got,
    flow::Flow,
    ime::Ime,
    mutter::{Clip, Room},
    notice, Spot,
};
pub use clip::*;
pub use hand::*;
use room::*;
pub use screen::*;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*},
        mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, TrySendError},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};
pub use talk::*;
use tsunagu_net::{place, In, Pane};
/// 世界の時刻との差（秒）。zip の日付のため
pub fn zone(t: i64) -> i64 {
    #[repr(C)]
    struct Tm {
        a: [i32; 9],
        off: i64,
        z: *const u8,
    }
    extern "C" {
        fn localtime_r(t: *const i64, o: *mut Tm) -> *mut Tm;
    }
    unsafe {
        let mut o: Tm = std::mem::zeroed();
        if localtime_r(&t, &mut o).is_null() {
            0
        } else {
            o.off
        }
    }
}
pub fn init() {}
pub fn brisk(_: bool) {}
pub fn fence() -> u32 {
    0
}
pub fn home() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("HOME").expect("HOME が無い"))
        .join(".local/share/tsunagu/host")
}
pub fn name() -> String {
    tsunagu_net::book::host()
}
pub fn run() -> ! {
    loop {
        std::thread::park()
    }
}
pub fn as_user<T>(f: impl FnOnce() -> T) -> Option<T> {
    Some(f())
}
pub fn inbox() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".cache/tsunagu/clip"))
}
/// 糸が終わるときに（落ちたときも）、必ず旗を立てる
struct End(Arc<AtomicBool>);
impl Drop for End {
    fn drop(&mut self) {
        self.0.store(true, SeqCst)
    }
}
/// いま鳴っている音（既定の出口）を、自作の縮め方で渡す。1 秒より長い無音は送らない
pub fn sound(
    end: &std::sync::atomic::AtomicBool,
    _: bool,
    _: bool,
    mut out: impl FnMut(u8, Vec<u8>) -> bool,
) {
    let from = std::env::var("TSU_SOUND_FROM").unwrap_or_default();
    let mut w = tsunagu_net::wave::Wave::default();
    let mut quiet = 0;
    let mut go = true;
    let mut was = String::new();
    while go && !end.load(SeqCst) {
        let r = crate::pulse::record(&from, end, &mut |v| {
            quiet = if v.iter().any(|x| x.unsigned_abs() > 1) {
                0
            } else {
                quiet + v.len()
            };
            if quiet < 96_000 {
                go = w.put(v, &mut |p| out(13, p))
            }
            go
        });
        if let Err(e) = r {
            let e = e.to_string();
            if e != was {
                eprintln!("音を取り出せない: {e}");
                was = e
            }
        }
        for _ in 0..20 {
            if end.load(SeqCst) || !go {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50))
        }
    }
} // 音の係が入れ替わったときは、つなぎ直す
