//! 番人: 命令を 1 つ抱え、出力を記録し、見に来た人に渡す。終わったら番号を残して居なくなる
use super::{log::Log, *};
use std::sync::Condvar;

/// 記録と、命令が終わったか
struct Book {
    log: Log,
    end: Option<i32>,
}
struct Desk {
    book: Mutex<Book>,
    more: Condvar,
    about: About,
    typed: mpsc::SyncSender<Option<Vec<u8>>>,
    term: Option<Mutex<pty::Term>>,
    stop: Mutex<mpsc::Sender<()>>,
    pass: [u8; 32],
    seen: AtomicUsize,
}
/// tsh --keeper 置き場
pub(crate) fn guard(d: &Path) -> Result<i32, E> {
    let lock = fs::File::create(d.join("lock"))?;
    lock.try_lock()?;
    let about = About::read(d).ok_or("命令の素性を読めません")?;
    let end = |c: i32| whole(&d.join("end"), c.to_string().as_bytes());
    let book = Log::new(&d.join("log"))?;
    let all: Arc<std::sync::OnceLock<Arc<Desk>>> = Arc::default();
    let first = Arc::new(Mutex::new(Some(book)));
    // 命令の出力は、机ができる前にも来うる。それまでは、ここで待たせる
    let a = all.clone();
    let add: Sink = Arc::new(move |k, b| {
        let d = a.wait();
        let ok = d.book.lock().unwrap().log.add(k, b).is_ok();
        d.more.notify_all();
        ok
    });
    let mut kid = match launch(about.tty, about.size, &about.cmd, add) {
        Ok(k) => k,
        Err(e) => {
            let mut l = first.lock().unwrap().take().unwrap();
            l.add(0x31, format!("始められません: {e}\n").as_bytes())?;
            end(127)?;
            return Ok(0);
        }
    };
    let typed = feed(kid.stdin.take(), about.tty);
    if !about.tty {
        let _ = typed.send(None); // 端末でない命令には、打つ物が無い
    }
    let mut pass = [0; 32];
    core::proto::Rng::fill(&mut Os, &mut pass).ok_or("乱数が取れない")?;
    let (stop, stopped) = mpsc::channel();
    let log = first.lock().unwrap().take().unwrap();
    let desk = Arc::new(Desk {
        book: Mutex::new(Book { log, end: None }),
        more: Condvar::new(),
        about: about.clone(),
        typed,
        term: kid.term.take().map(Mutex::new),
        stop: Mutex::new(stop),
        pass,
        seen: AtomicUsize::new(0),
    });
    let _ = all.set(desk.clone());
    let l = TcpListener::bind("127.0.0.1:0")?;
    let hex: String = pass.iter().map(|b| format!("{b:02x}")).collect();
    let port = l.local_addr()?.port();
    whole(&d.join("port"), format!("{port} {hex}").as_bytes())?;
    let k = desk.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let k = k.clone();
            std::thread::spawn(move || {
                k.seen.fetch_add(1, SeqCst);
                visit(&k, s);
                k.seen.fetch_sub(1, SeqCst);
            });
        }
    });
    let code = kid.wait(&stopped, &|| true);
    let code = match code {
        Some(c) => {
            kid.drain(about.tty, &stopped, &|| true);
            c
        }
        None => 130,
    };
    end(code)?;
    desk.book.lock().unwrap().end = Some(code);
    desk.more.notify_all();
    pty::done(kid.pid);
    // 見ている人が、終わりまで受け取るのを待つ（来ない人は待たない。記録から渡せる）
    let t = Instant::now();
    while desk.seen.load(SeqCst) > 0 && t.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20))
    }
    Ok(0)
}
/// 見に来た人 1 人。はじめの 1 通は、合言葉 32 ‖ 用（0x2b 止める・0x29 見る ‖ 桁 u16 ‖ 行 u16 ‖ 場所 u64）
fn visit(k: &Arc<Desk>, mut s: TcpStream) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let Some(m) = recv(&mut s) else { return };
    let same = m.len() > 32 && m[..32].iter().zip(&k.pass).fold(0, |a, (x, y)| a | x ^ y) == 0;
    if !same {
        return;
    }
    match m[32..] {
        [0x2b] => {
            let _ = k.stop.lock().unwrap().send(());
            // 止まったのを見届けてから閉じる
            let mut b = k.book.lock().unwrap();
            let t = Instant::now();
            while b.end.is_none() && t.elapsed() < Duration::from_secs(15) {
                b = k
                    .more
                    .wait_timeout(b, Duration::from_millis(500))
                    .unwrap()
                    .0
            }
        }
        [0x29, c0, c1, r0, r1, ref at @ ..] if at.len() == 8 => {
            let _ = s.set_read_timeout(None);
            let size = (u16::from_le_bytes([c0, c1]), u16::from_le_bytes([r0, r1]));
            let at = u64::from_le_bytes(at.try_into().unwrap());
            let Ok(r) = s.try_clone() else { return };
            let k2 = k.clone();
            std::thread::spawn(move || hear(&k2, r));
            show(k, &mut s, at, size);
            let _ = s.shutdown(Shutdown::Both);
        }
        _ => (),
    }
}
/// 打った物と大きさを受ける
fn hear(k: &Desk, mut r: TcpStream) {
    while let Some(m) = recv(&mut r) {
        match (wire::up(&m), &k.term) {
            (Some(Up::Data(d)), Some(_)) => {
                if k.typed.send(Some(d)).is_err() {
                    break;
                }
            }
            (Some(Up::Size(c, r)), Some(t)) => pty::size(&t.lock().unwrap(), c, r),
            _ => (),
        }
    }
    let _ = r.shutdown(Shutdown::Both);
}
fn show(k: &Desk, s: &mut TcpStream, at: u64, (c, r): (u16, u16)) {
    let tty = k.about.tty;
    let (mut at, fresh, lost, any) = {
        let mut b = k.book.lock().unwrap();
        let any = b.log.end > 0;
        let (p, lost) = b.log.start(at, tty);
        (p, at == FRESH, lost, any)
    };
    if !begin_with(&mut |d| send(s, d), at, tty && fresh && any, lost) {
        return;
    }
    if let Some(t) = &k.term {
        let t = t.lock().unwrap();
        if fresh && any {
            pty::size(&t, c, (r - 1).max(1)); // 全画面のソフトに描き直させる
            std::thread::sleep(Duration::from_millis(60))
        }
        pty::size(&t, c, r)
    }
    // 前に出た分。端末への問い合わせ（場所や種類を聞く字）は、いま答えると打った物に混ざるので除く
    let old = if fresh {
        k.book.lock().unwrap().log.end
    } else {
        0
    };
    loop {
        let mut b = k.book.lock().unwrap();
        if at < b.log.start(at, false).0 {
            at = b.log.start(at, false).0 // 追い付けないうちに捨てられた
        }
        let p = match b.log.read(at) {
            Some(p) => p,
            None => match b.end {
                Some(c) => {
                    drop(b);
                    send(s, &msg(0x32, &c.to_le_bytes()));
                    return;
                }
                None => {
                    b = k.more.wait_timeout(b, Duration::from_secs(5)).unwrap().0;
                    drop(b);
                    continue;
                }
            },
        };
        drop(b);
        let quiet = tty && at < old;
        at = p.0;
        if !send(s, &piece(p, quiet)) {
            return;
        }
    }
}
/// 見せ始めるときの前置き
pub(super) fn begin_with(
    send: &mut dyn FnMut(&[u8]) -> bool,
    at: u64,
    clear: bool,
    lost: bool,
) -> bool {
    let mut ok = send(&[0x33]);
    if clear {
        ok &= send(&piece((at, 0x30, b"\x1b[0m\x1b[2J\x1b[H".to_vec()), false))
    }
    if lost {
        let m = "（これより前の出力は、多すぎるので捨てました）\n";
        ok &= send(&piece((at, 0x31, m.into()), false))
    }
    ok
}
/// 頼む側へ渡す形: 0x35 ‖ 次の場所 u64 ‖ 種類 ‖ 中身
pub(super) fn piece((at, kind, mut d): log::Piece, quiet: bool) -> Vec<u8> {
    if quiet {
        for q in [
            &b"\x1b[6n"[..],
            b"\x1b[c",
            b"\x1b[0c",
            b"\x1b[>c",
            b"\x1b[>0c",
        ] {
            while let Some(i) = d.windows(q.len()).position(|w| w == q) {
                d.drain(i..i + q.len());
            }
        }
    }
    [&[0x35][..], &at.to_le_bytes(), &[kind], &d].concat()
}
