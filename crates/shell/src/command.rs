//! 命令やシェルを動かし、打った物と出力を運ぶ（動かす側）
use super::*;

type Input = Box<dyn Write + Send>;
/// 命令を動かす。相手が離れるか、登録が取り消されたら止める
pub(crate) fn command(
    w: Work,
    next: impl FnMut() -> Option<Up> + Send + 'static,
    tty: bool,
    (cols, rows): (u16, u16),
    cmd: &str,
    ok: impl Fn() -> bool,
) {
    let what: String = cmd.chars().filter(|c| !c.is_control()).take(200).collect();
    w.log(&match &what[..] {
        "" => "始め シェル".into(),
        c => format!("始め 命令 {c}"),
    });
    let sent = Arc::new(Mutex::new(Instant::now()));
    let started = if tty {
        pty::with_tty(cmd, cols, rows).map(|(kid, o, i, term)| {
            let pumps = vec![pump(&w.out, &sent, Box::new(o), 0x30)];
            (Run::T(kid), Some(Box::new(i) as Input), Some(term), pumps)
        })
    } else {
        pty::plain(cmd).map(|mut c| {
            let (o, e) = (c.stdout.take().unwrap(), c.stderr.take().unwrap());
            let pumps = vec![
                pump(&w.out, &sent, Box::new(o), 0x30),
                pump(&w.out, &sent, Box::new(e), 0x31),
            ];
            let i = c.stdin.take().map(|i| Box::new(i) as Input);
            (Run::P(c), i, None, pumps)
        })
    };
    let (mut run, stdin, term, pumps) = match started {
        Ok(x) => x,
        Err(e) => {
            w.err(&format!("始められません: {e}\n"));
            return w.finish(127);
        }
    };
    let pid = run.id();
    let typed = feed(stdin, tty);
    let gone = listen_up(&w, next, typed, term);
    let code = wait_end(&mut run, pid, &gone, &ok);
    if let Some(c) = code {
        drain(&pumps, &sent, tty, &gone, &ok);
        w.log(&format!("終わり {c}"))
    } else {
        w.log("切れた")
    }
    pty::done(pid);
    match code {
        Some(c) => w.finish(c),
        // 取り消し・切れたときは、相手が受け取るのを待たない
        None => w.drop(),
    }
}
/// 出力を送り続ける。sent は、最後に送れた時刻
fn pump(
    out: &Out,
    sent: &Arc<Mutex<Instant>>,
    mut f: Box<dyn Read + Send>,
    kind: u8,
) -> std::thread::JoinHandle<()> {
    let (out, sent) = (out.clone(), sent.clone());
    std::thread::spawn(move || {
        let mut b = vec![0; 65536];
        while let Ok(n @ 1..) = f.read(&mut b) {
            if !put(&out, &msg(kind, &b[..n])) {
                break;
            }
            *sent.lock().unwrap() = Instant::now()
        }
    })
}
/// 打った物を命令に渡す係。別の糸にするのは、命令が読まずに詰まっても、大きさの変更や切断に気づけるように。None は打ち終わり
fn feed(stdin: Option<Input>, tty: bool) -> mpsc::SyncSender<Option<Vec<u8>>> {
    let (q, qr) = mpsc::sync_channel::<Option<Vec<u8>>>(64);
    std::thread::spawn(move || {
        let mut stdin = stdin;
        for d in qr {
            let end = d.is_none();
            // 端末では、口を閉じるかわりに Ctrl＋D を打つ
            let d = d.unwrap_or(if tty { vec![4] } else { vec![] });
            if stdin.as_mut().is_some_and(|i| i.write_all(&d).is_err()) || end && !tty {
                stdin = None
            }
        }
    });
    q
}
/// 相手から来る物を受け続ける。相手が離れたら知らせる
fn listen_up(
    w: &Work,
    mut next: impl FnMut() -> Option<Up> + Send + 'static,
    typed: mpsc::SyncSender<Option<Vec<u8>>>,
    term: Option<pty::Term>,
) -> mpsc::Receiver<()> {
    let (gone, rx) = mpsc::channel();
    let (end, dead, cut) = (w.end.clone(), w.dead.clone(), knife(&w.out));
    std::thread::spawn(move || {
        // 命令が読まないときも、線が死んだことに気づけるよう、待ちきりにしない
        let give = |d: Option<Vec<u8>>| {
            let mut d = d;
            loop {
                match typed.try_send(d) {
                    Ok(()) => return true,
                    Err(mpsc::TrySendError::Full(x)) if !dead.load(SeqCst) && !end.load(SeqCst) => {
                        d = x;
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    _ => return false,
                }
            }
        };
        while let Some(m) = next() {
            let go = match m {
                Up::Data(d) => give(Some(d)),
                Up::Eof => give(None),
                Up::Size(c, r) => {
                    if let Some(t) = &term {
                        pty::size(t, c, r)
                    }
                    true
                }
                Up::Alive => true,
                _ => false,
            };
            if !go {
                break;
            }
        }
        let _ = gone.send(());
        if !end.load(SeqCst) {
            cut()
        }
    });
    rx
}
/// 命令が終わるのを待ち、終わりの番号を返す。相手が離れたか、登録が取り消されたら、命令を止めて None
fn wait_end(
    run: &mut Run,
    pid: u32,
    gone: &mpsc::Receiver<()>,
    ok: &impl Fn() -> bool,
) -> Option<i32> {
    let mut t = Instant::now();
    loop {
        match run.poll() {
            Ok(Some(c)) => return Some(c),
            Err(_) => return None,
            _ => (),
        }
        let mut stop = gone.recv_timeout(Duration::from_millis(15)).is_ok();
        if t.elapsed() > Duration::from_secs(3) {
            t = Instant::now();
            stop |= !ok()
        }
        if stop {
            break;
        }
    }
    // まず「端末が閉じた」と伝え、2 秒で終わらなければ止める
    pty::hangup(pid);
    for _ in 0..40 {
        if matches!(run.poll(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50))
    }
    pty::end(pid);
    run.wait();
    None
}
/// 残りの出力を送りきるのを待つ。端末は、裏に残した物が口を持っていることがあるので、1 秒何も出なければ終わりとする
fn drain(
    pumps: &[std::thread::JoinHandle<()>],
    sent: &Mutex<Instant>,
    tty: bool,
    gone: &mpsc::Receiver<()>,
    ok: &impl Fn() -> bool,
) {
    let t = Instant::now();
    *sent.lock().unwrap() = t;
    while pumps.iter().any(|p| !p.is_finished()) && t.elapsed() < Duration::from_secs(3600) {
        let quiet = tty && sent.lock().unwrap().elapsed() > Duration::from_secs(1);
        let left = gone.try_recv().is_ok() || t.elapsed() > Duration::from_secs(3) && !ok();
        if quiet || left {
            break;
        }
        std::thread::sleep(Duration::from_millis(5))
    }
}
/// 動かしている物（管でつないだ物か、端末の中の物）
enum Run {
    P(std::process::Child),
    T(pty::Kid),
}
impl Run {
    fn id(&self) -> u32 {
        match self {
            Run::P(c) => c.id(),
            Run::T(k) => k.id(),
        }
    }
    fn poll(&mut self) -> std::io::Result<Option<i32>> {
        match self {
            Run::P(c) => Ok(c.try_wait()?.map(|s| {
                #[cfg(unix)]
                {
                    use std::os::unix::process::ExitStatusExt;
                    s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0))
                }
                #[cfg(windows)]
                {
                    s.code().unwrap_or(1)
                }
            })),
            Run::T(k) => k.poll(),
        }
    }
    fn wait(&mut self) {
        match self {
            Run::P(c) => {
                let _ = c.wait();
            }
            Run::T(k) => k.wait(),
        }
    }
}
