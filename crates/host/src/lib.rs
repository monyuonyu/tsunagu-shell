//! 画面を見せる側。登録した相手だけに画面を送り、マウスと文字を受け取る。命令の実行は無い。ファイルに触るのは、クリップボードの受け渡しだけ
//!   tsunagu [--listen 番地:番号] [--data フォルダ]   待つ      tsunagu --pair 名前   登録用のコードを出す（10 分・1 台だけ）
//! 単独の tsunagu と、tsh --desk（1 つのファイルで配るとき）の両方から使う
mod desk;
mod live;
mod look;
mod qr;
mod show;
mod zip;

// 機械ごとの部品。os は「画面・操作・クリップボードの窓口」、ui は「見せる係の動かし方」で、どちらの機械でも同じ形
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
#[macro_use]
mod windows;
#[cfg(windows)]
use windows::split as ui;
#[cfg(windows)]
pub use windows::*;
/// 試験用: 本物の画面のかわりに試し絵を出す
#[cfg(feature = "demo")]
#[path = "demo.rs"]
mod os;

pub use live::*;
pub use look::*;
use show::*;
use std::{
    fs,
    net::{Shutdown, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering::*},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tsunagu_net::{
    book::*,
    core::proto::{Session, MAX},
    *,
};
/// 自分をもう一度起こすときに、頭に付ける物（tsh なら「--desk 」）
pub(crate) static PRE: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
/// この機械の名簿のフォルダー（画面も命令も、--data を付けなければここ）。TSH_DATA・TSH_DIR で変えられる。Windows で、電源が入ったときから動く形で入れてあれば、その係の物
pub fn data() -> PathBuf {
    if let Some(d) = std::env::var_os("TSH_DATA") {
        return d.into();
    }
    if let Some(d) = std::env::var_os("TSH_DIR") {
        return PathBuf::from(d).join("host");
    }
    #[cfg(windows)]
    if let Some(d) = std::env::var_os("ProgramData")
        .map(|d| PathBuf::from(d).join("tsunagu"))
        .filter(|d| d.is_dir())
    {
        return d;
    }
    os::home()
}
/// a は、プログラムの名前を除いた残り
pub fn start(a: Vec<String>, pre: &'static str) {
    let _ = PRE.set(pre);
    let opt = |k: &str| {
        a.iter()
            .position(|x| x == k)
            .and_then(|i| a.get(i + 1))
            .cloned()
    };
    let has = |k: &str| a.iter().any(|x| x == k);
    if has("--child") {
        std::thread::spawn(|| {
            let mut b = [0; 64];
            while matches!(std::io::Read::read(&mut std::io::stdin(), &mut b), Ok(1..)) {}
            std::process::exit(0)
        });
    } // 親（tsh --serve）が終われば、管が切れて一緒に終わる
    let dir = opt("--data").map(PathBuf::from).unwrap_or_else(data);
    let text = has("--text");
    let say = |m: &str| if text { println!("{m}") } else { os::notice(m) };
    if let Err(e) = run(&dir, &opt, &has, text, &say) {
        say(&format!("できませんでした: {e}"));
        std::process::exit(1)
    }
}
fn sure(y: Option<bool>) -> std::io::Result<bool> {
    y.ok_or_else(|| std::io::Error::other("確かめの窓を出せません。端末（黒い窓）で、--text を付けて動かしてください（tsh --desk --allow '鍵' --as 名前 --text など）"))
}
fn run(
    dir: &Path,
    opt: &dyn Fn(&str) -> Option<String>,
    has: &dyn Fn(&str) -> bool,
    text: bool,
    say: &dyn Fn(&str),
) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        if has("--hands") {
            split::hands()
        }
        if has("--tray") {
            os::init();
            os::fence();
            split::tray()
        }
        if has("--stop") {
            say(if split::stop() {
                "切りました"
            } else {
                "動いていません"
            });
            return Ok(());
        }
        if has("--boss") {
            fs::create_dir_all(dir)?;
            split::boss(dir, &opt("--listen").unwrap_or("0.0.0.0:7411".into()))
        }
        if has("--front") {
            split::join()
        }
    }
    fs::create_dir_all(dir)?;
    os::init();
    if has("--list") {
        let r = edit(dir, |r| r.clone())?;
        say(&if r.is_empty() {
            "登録した端末はありません".into()
        } else {
            r.iter()
                .map(|r| {
                    if r.waiting() {
                        format!("{}（登録待ち）", r.name)
                    } else if !shared(dir) {
                        r.label()
                    } else {
                        format!(
                            "{}　{}",
                            r.label(),
                            if commands(dir).is_ok_and(|c| c.contains(&r.peer.fp)) {
                                "画面・命令"
                            } else {
                                "画面"
                            }
                        )
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        });
        return Ok(());
    }
    if let Some(x) = opt("--remove") {
        let n = remove(dir, &x)?;
        if n == 0 {
            return Err(std::io::Error::other(
                "その名前か番号の端末は、登録されていません",
            ));
        }
        say(&format!("{n} 台を取り消しました"));
        return Ok(());
    }
    if let Some(x) = opt("--approve") {
        let n = approve(dir, &x)?;
        say(&if n > 0 {
            format!("番号 {x} の端末を、次につないだときに登録します")
        } else {
            "登録待ちの端末がありません".into()
        });
        return Ok(());
    }
    let mine = || -> std::io::Result<String> {
        Ok(key_line(
            &identity(dir)?,
            &opt("--name").unwrap_or_else(host),
        ))
    };
    if has("--key") {
        let k = mine()?;
        if text {
            println!("{k}")
        } else {
            os::give(&k)
        }
        return Ok(());
    }
    if let Some(k) = opt("--allow") {
        say(&format!(
            "{} を許しました",
            allow(dir, &opt("--as").unwrap_or("端末".into()), &k)?
        ));
        return Ok(());
    }
    if has("--allow-ask") {
        let Some(k) = os::ask() else { return Ok(()) };
        let c = unline(&k)?;
        let n = number(c[..32].try_into().unwrap());
        if !sure(os::confirm(&format!("この鍵の端末から、この画面を見て操作できるようにしますか？\n\n端末のページに出ている番号は\n\n　　{n}\n\nのはずです。違うときは「いいえ」を押してください。"), || true))? { return Ok(()) }
        allow(dir, k.split_whitespace().nth(2).unwrap_or("端末"), &k)?;
        os::give(&mine()?);
        return Ok(());
    }
    if has("--renew") {
        if !text && !sure(os::confirm("全部の端末の登録を取り消し、この機械の鍵も作り直します。\n端末をなくしたときに使います。よいですか？", || true))? { return Ok(()) }
        renew(dir)?;
        say("全部取り消しました。つながっている端末も数秒で切れます");
        return Ok(());
    }
    let me = identity(dir)?;
    if let Some(n) = opt("--pair") {
        let psk = pending(dir, &n, if text { "auto" } else { "" })?;
        let c = b64(&[&me.fp()[..], &psk].concat());
        if text {
            println!("{c}");
            return Ok(());
        }
        if os::show_code(&c, &opt("--url").unwrap_or_default()) {
            edit(dir, |b| b.retain(|r| !(r.waiting() && r.peer.psk == psk)))?
        }
        return Ok(());
    } // 窓を閉じたら、コードも使えなくする
    let l = TcpListener::bind(opt("--listen").unwrap_or("0.0.0.0:7411".into()))?;
    log(dir, &format!("始めた 囲い {}/4", os::fence()));
    let seen = Arc::new(Mutex::new(Seen::since(now())));
    let d = dir.to_owned();
    std::thread::spawn(move || {
        let mut id = fs::read(d.join("id.bin")).ok();
        let mut me = Arc::new(me);
        for s in callers(&l) {
            let v = fs::read(d.join("id.bin")).ok();
            if v.is_some() && v != id {
                if let Ok(n) = identity(&d) {
                    me = Arc::new(n);
                    id = v
                }
            }
            let (d, m, k) = (d.clone(), me.clone(), seen.clone());
            std::thread::spawn(move || serve(s, &d, &m, &k));
        }
    });
    ui::status("待っています");
    #[cfg(windows)]
    if split::split() {
        loop {
            std::thread::park()
        }
    }
    os::run()
}
#[cfg(test)]
mod tests {
    #[test]
    fn plans() {
        let p = |b: f64, n| super::plan(1920, 1200, b, n, false);
        assert_eq!(p(20e6, None), (1920, 1200, 60));
        assert_eq!(p(3e6, None), (1440, 896, 60));
        assert_eq!(p(1.5e6, None), (960, 608, 60));
        assert_eq!(p(0.7e6, None), (960, 608, 30));
        assert_eq!(p(0.1e6, None), (720, 448, 30));
        assert_eq!(p(5e6, Some((1440, 896, 60))), (1440, 896, 60));
        assert_eq!(p(8e6, Some((1440, 896, 60))), (1920, 1200, 60));
        assert_eq!(super::plan(1367, 769, 50e6, None, false), (1360, 768, 60));
        let (a, b, _) = super::plan(5120, 1440, 90e6, None, false);
        assert!(
            a <= 4096 && b <= 2304 && a * 1440 / b / 100 == 51,
            "{a} {b}"
        );
        assert_eq!(super::plan(5120, 1440, 90e6, None, true), (5120, 1440, 60));
        let (a, b, _) = super::plan(1440, 3440, 90e6, None, false);
        assert!(b <= 2304 && a <= 1008, "{a} {b}")
    }
}
/// 試験用: QR のます目
pub fn qr_make(t: &str) -> Option<Vec<Vec<bool>>> {
    qr::make(t.as_bytes())
}
/// 試験用: 机の係を直接動かす（examples/copy.rs）
#[doc(hidden)]
pub mod trial {
    pub use crate::{
        desk::Got,
        os::{clip_take, clip_text, init, Held, Screen},
        Spot, KEEP,
    };
}
