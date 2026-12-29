//! 命令を打つ（SSH の代わり）。暗号と登録は、画面の遠隔操作と同じ物を使う
//!   動かす側: tsh --serve 番地:番号　　tsh --pair 名前（登録のコードを出し、相手の番号を聞く）　　--list　--remove 名前　--renew
//!   鍵で許す（SSH と同じ）: 頼む側の --key を、動かす側で --allow 名前 鍵。動かす側の --serve-key を、頼む側で --add 名前 番地:番号 鍵
//!   頼む側:   tsh --add 名前 番地:番号（コードは聞かれる）　　tsh 名前　　tsh 名前 -- 命令　　tsh cp 元 名前:先（逆も。フォルダーは cp -r）
mod book;
mod call;
mod command;
mod copy;
mod enrol;
mod fwd;
mod half;
mod keep;
mod line;
#[cfg(unix)]
mod linux;
mod listen;
mod serve;
mod tree;
#[cfg(windows)]
mod windows;
mod wire;

#[cfg(unix)]
use linux::*;
#[cfg(windows)]
use windows::*;

use book::*;
use call::*;
use command::*;
use copy::*;
use enrol::*;
use keep::serve_kept;
use listen::*;
use serve::*;
use std::{
    fs,
    io::{BufRead, IsTerminal, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::*},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tsunagu_net::{
    book::*,
    core::proto::{Rx, Session, Tx, MAX},
    *,
};
use wire::{msg, Up};
type E = Box<dyn std::error::Error>;
const IDLE: Duration = Duration::from_secs(45);
struct Seat(&'static AtomicUsize);
impl Drop for Seat {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}
fn seat(a: &'static AtomicUsize, max: usize) -> Option<Seat> {
    let ok = a.fetch_add(1, SeqCst) < max;
    let s = Seat(a);
    ok.then_some(s)
}
type Out = Arc<Mutex<(TcpStream, Tx)>>;
fn put(o: &Out, m: &[u8]) -> bool {
    let Ok(mut g) = o.lock() else { return false };
    let (s, t) = &mut *g;
    let ok = write(s, t, m).is_some();
    if !ok {
        let _ = s.shutdown(Shutdown::Both);
    }
    ok
}
/// 15 秒ごとに「生きている」と送る。線が切れたら終わる
fn beat(o: &Out, end: &Arc<AtomicBool>) -> Arc<AtomicBool> {
    let dead = Arc::new(AtomicBool::new(false));
    let (o, end, d) = (o.clone(), end.clone(), dead.clone());
    std::thread::spawn(move || {
        let mut t = Instant::now();
        while !end.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(500));
            if t.elapsed() > Duration::from_secs(15) {
                t = Instant::now();
                if !put(&o, &[0x2f]) {
                    d.store(true, SeqCst);
                    return;
                }
            }
        }
    });
    dead
}
/// 線を切るための口。送っている最中（out の錠が取られたまま止まっている）でも切れるよう、別に持つ
fn knife(o: &Out) -> impl Fn() + Send + 'static {
    let s = o.lock().ok().and_then(|g| g.0.try_clone().ok());
    move || {
        if let Some(s) = &s {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().is_some_and(|x| x == "--desk") {
        #[cfg(windows)]
        if !a.iter().any(|x| x == "--text" || x == "--child") {
            pty::lone()
        }
        tsunagu_host::start(a[1..].to_vec(), "--desk ");
        return ExitCode::SUCCESS;
    }
    match go() {
        Ok(c) => ExitCode::from(u8::try_from(c).unwrap_or(255)),
        Err(e) => {
            eprintln!("tsh: {e}");
            ExitCode::from(255)
        }
    }
}
/// この人の設定と鍵の置き場。TSH_DIR で変えられる
fn home_dir() -> Result<PathBuf, E> {
    let (var, name) = if cfg!(windows) {
        ("LOCALAPPDATA", "tsh")
    } else {
        ("HOME", ".config/tsh")
    };
    let dir = match (std::env::var_os("TSH_DIR"), std::env::var_os(var)) {
        (Some(d), _) => d.into(),
        (_, Some(h)) => Path::new(&h).join(name),
        _ => return Err("家のフォルダが分かりません".into()),
    };
    fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?
    }
    Ok(dir)
}
/// 相手で命令を動かす（空なら、いつものシェル）。tty は端末として
fn remote(dir: &Path, host: &str, tty: bool, cmd: &str) -> Result<i32, E> {
    let (cols, rows) = pty::window();
    let m = wire::open(tty, cols, rows, cmd);
    let (i, mut o) = (Box::new(std::io::stdin()), std::io::stdout());
    call(dir, host, &m, tty, Some(i), &mut o)
}
/// 窓を出す（view が無ければ、相手の一覧）
#[cfg(windows)]
fn window(dir: &Path, view: Option<&str>) -> Result<i32, E> {
    if !gui::seat() {
        return Err("画面の無い所では、窓を出せません".into());
    }
    pty::alone();
    gui::run(dir, view)
}
#[cfg(unix)]
fn window(dir: &Path, view: Option<&str>) -> Result<i32, E> {
    if !x11::seat() {
        return Err("画面の無い所では、窓を出せません".into());
    }
    let Some(n) = view else {
        return pick::run(dir);
    };
    let r = x11::run(dir, n);
    if let Err(e) = &r {
        // アイコンから開いたときは、わけを読む所が無いので、机の知らせに出す（一覧から開いたときは、一覧が出す）
        let list = std::env::var("TSH_LIST").ok();
        let parent = std::os::unix::process::parent_id().to_string();
        if !std::io::stderr().is_terminal() && list != Some(parent) {
            let a = ["-a", "tsh", "-i", "tsunagu", n, &e.to_string()];
            let _ = Command::new("notify-send").args(a).status();
        }
    }
    r
}
fn go() -> Result<i32, E> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let v: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
    let dir = &home_dir()?;
    fold(dir)?;
    // 待つ側の置き場。使う命令のときだけ作る
    let serving = matches!(
        v.first(),
        Some(
            &("--serve"
                | "--share"
                | "--list"
                | "--remove"
                | "--serve-key"
                | "--allow"
                | "--renew"
                | "--pair"
                | "--code"
                | "--approve")
        )
    );
    let sd = &dir.join("serve");
    if serving {
        fs::create_dir_all(sd)?
    }
    if matches!(v.first(), Some(&("--pair" | "--allow" | "--code"))) {
        begin(sd)?
    }
    match v[..] {
        // 待つ側
        ["--serve", at, ref o @ ..] => listen(sd, at, o),
        ["--keeper", d] => keep::keeper(Path::new(d)),
        ["--share"] => share(sd),
        ["--commands", n, x @ ("on" | "off")] => command_right(n, x == "on"),
        ["--list"] => show_list(dir, sd),
        ["--remove", x] => take_out(sd, x),
        ["--serve-key"] => serve_key(sd),
        ["--allow", n, ref k @ ..] if !k.is_empty() => let_in(sd, n, &k.join(" ")),
        ["--renew"] => start_over(sd),
        ["--pair", n] => pair(sd, n),
        ["--code", n] => code(sd, n),
        ["--approve", n] => say_yes(sd, n),
        // 頼む側
        ["--key"] => {
            println!("{}", key_line(&identity(dir)?, &host()));
            Ok(0)
        }
        ["--add", n, at] => add(dir, n, at, None),
        ["--add", n, at, ref k @ ..] => add(dir, n, at, Some(k.join(" "))),
        ["--screen", n, at, ref k @ ..] if !k.is_empty() => {
            note(dir, n, at, &k.join(" "))?;
            println!("画面の相手に「{n}」を足しました");
            Ok(0)
        }
        ["--forget", n] => {
            let k = lines(dir)?.len();
            forget(dir, n)?;
            if lines(dir)?.len() == k {
                return Err(format!("「{n}」は、行き先の一覧にありません").into());
            }
            println!("行き先の「{n}」を消しました（相手の機械の登録は残ります）");
            Ok(0)
        }
        ["cp", "-r", x, y] => cpr(dir, x, y),
        ["cp", x, y] => cp(dir, x, y),
        // 窓
        #[cfg(windows)]
        [] | ["--gui"] if gui::seat() => window(dir, None),
        #[cfg(unix)]
        [] | ["--gui"] if x11::seat() => window(dir, None),
        ["--view", n] => window(dir, Some(n)),
        // 入る・命令・口の受け渡し
        [h, ref o @ ..] if !h.starts_with('-') => match *o {
            [] => remote(dir, h, pty::tty(), ""),
            ["-t", "--", ref c @ ..] if !c.is_empty() => remote(dir, h, true, &c.join(" ")),
            ["--", ref c @ ..] if !c.is_empty() => remote(dir, h, false, &c.join(" ")),
            ["--keep", n] | ["--keep", n, "-t"] => keep::hold(dir, h, n, true, ""),
            ["--keep", n, "--", ref c @ ..] if !c.is_empty() => {
                keep::hold(dir, h, n, false, &c.join(" "))
            }
            ["--keep", n, "-t", "--", ref c @ ..] if !c.is_empty() => {
                keep::hold(dir, h, n, true, &c.join(" "))
            }
            ["--keeps"] => keep::table(dir, h),
            ["--stop", n] => keep::stop(dir, h, n),
            ["-L" | "-D" | "-R", ..] => forward(dir, h, o),
            _ => usage(),
        },
        _ => usage(),
    }
}
fn usage() -> Result<i32, E> {
    eprintln!("{USAGE}");
    Ok(2)
}
const USAGE: &str = "\
使い方:
  tsh                   相手の一覧の窓を出す（画面の無い所ではこの説明）
  tsh 名前              入る（名前は、あだ名か、登録した番地）
  tsh 名前 -- 命令      命令を 1 つ動かす（画面を使う物は 名前 -t -- 命令）
  tsh 名前 --keep 呼び名             離れても残る端末に入る（無ければ作る。Ctrl＋] で離れ、同じ命令で戻る）
  tsh 名前 --keep 呼び名 -- 命令     線が切れても続く形で動かす（切れたら自分でつなぎ直す）
  tsh 名前 --keeps　--stop 呼び名    残る命令の一覧・止める（終わった物は記録を消す）
  tsh cp 元 名前:先     写す（逆も。フォルダーごとは tsh cp -r 元 名前:先）
  tsh 名前 -L 8080:localhost:80   手元の 8080 番を、相手から見た localhost:80 へ（何組でも。止めるまで続く）
  tsh 名前 -D 1080      手元の 1080 番を SOCKS5 の出口にする（通信は相手の機械から出る）
  tsh 名前 -R 9000:localhost:80   相手の機械の中の 9000 番を、手元から見た localhost:80 へ
  tsh --add 名前 番地:番号 相手の鍵   行き先を登録（鍵のかわりに登録のコードでもよい）
  tsh --key　--serve-key     渡してよい鍵を出す（つなぐ側・動かす側）
  tsh --allow 名前 鍵         この鍵の相手を入れる
  tsh --screen 名前 番地:7411 相手の鍵   相手を登録（命令と共通）　　tsh --view 名前   その画面を開く
  tsh --forget 名前      行き先を消す（相手の機械の登録は残る）
  tsh --commands 名前か番号 on|off   登録した端末に、命令も許す・画面だけにする
  tsh --list　--remove 名前か番号　--renew　--pair 名前　--serve 番地:番号（起こした人の権限で動く。--limited を付けると管理者の権限を捨てる）
  tsh --serve 番地:番号 --web 番地:番号 証明書.pem 鍵.pem   ブラウザの受け付けも始める（--show を足すと、この機械の画面を見せる。登録は tsh --desk --pair 名前）";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        let p = |n: u8| Peer {
            fp: [n; 32],
            psk: [n; 32],
        };
        let h = || {
            vec![
                ("win".to_string(), "192.0.2.2:7412".to_string(), p(1)),
                ("a".into(), "Box.example:7412".into(), p(2)),
                ("b".into(), "box.example:7413".into(), p(3)),
                ("six".into(), "[fe80::1]:7412".into(), p(4)),
                ("192.0.2.9".into(), "10.0.0.1:1".into(), p(5)),
                ("win2".into(), "192.0.2.2:7412".into(), p(1)),
            ]
        };
        let f = |n: &str| find(h(), n).ok().map(|x| x.2.fp[0]);
        for (n, w) in [
            ("win", Some(1)),
            ("192.0.2.2", Some(1)),
            ("192.0.2.2:7412", Some(1)),
            ("192.0.2.2:22", None),
            ("192.0.2.20", None),
            ("192.0.2", None),
            ("box.example", None),
            ("BOX.example:7413", Some(3)),
            ("fe80::1", Some(4)),
            ("[fe80::1]:7412", Some(4)),
            ("192.0.2.9", Some(5)),
            ("", None),
            ("nai", None),
        ] {
            assert_eq!(f(n), w, "{n}")
        }
    }
}
