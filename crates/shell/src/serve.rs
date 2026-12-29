//! 命令を動かす側（tsh --serve）
use super::*;

/// 取り消された相手の線は、使っている最中でも切る
pub(crate) fn guard(out: &Out, end: &Arc<AtomicBool>, ok: impl Fn() -> bool + Send + 'static) {
    let (cut, e) = (knife(out), end.clone());
    std::thread::spawn(move || {
        while !e.load(SeqCst) {
            std::thread::sleep(Duration::from_secs(3));
            if !ok() {
                return cut();
            }
        }
    });
}
pub(crate) fn serve(mut s: TcpStream, dir: &Path, me: &Id, seen: &Mutex<Seen>) {
    static WAIT: AtomicUsize = AtomicUsize::new(0);
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    let Some(w) = seat(&WAIT, 64) else { return };
    let ip = s.peer_addr().map(|a| a.to_string()).unwrap_or_default();
    let one = shared_book();
    let no = |e: String| {
        static AT: Mutex<Option<Instant>> = Mutex::new(None);
        let mut t = AT.lock().unwrap();
        if t.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            *t = Some(Instant::now());
            log(dir, &format!("名簿を読めないので、だれも通せない（{e}）"))
        }
    };
    let book = (|| -> std::io::Result<Vec<Row>> {
        let mut b = load(dir)?;
        if let Some(d) = &one {
            let c = commands(d)?;
            b.retain(|r| r.waiting());
            b.extend(
                load(d)?
                    .into_iter()
                    .filter(|r| !r.waiting() && c.contains(&r.peer.fp)),
            )
        }
        Ok(b)
    })();
    let book = match book {
        Ok(b) => b,
        Err(e) => return no(e.to_string()),
    }; // 許していない端末は、登録の無い相手と同じ（黙って切る）。登録待ちは、命令の側で出したコードの分だけ
    let peers: Vec<Peer> = book.iter().map(|r| r.peer.clone()).collect();
    let Some((se, who, fp)) = accept(&mut s, me, &peers, seen, || drop(w)) else {
        if let Some(m) = late(seen) {
            log(dir, &format!("{m} {ip}"))
        }
        return;
    };
    let mut row = book[who].clone();
    if row.waiting() {
        let t = Instant::now();
        let _ = s.set_read_timeout(Some(Duration::from_millis(300))); // 登録: 動かす側の人が、相手の番号を打つのを待つ
        loop {
            let Ok(b) = load(dir) else { return };
            let Some(r) = b.iter().find(|r| r.waiting() && r.peer.psk == row.peer.psk) else {
                return;
            };
            if r.allowed(&fp) {
                break;
            }
            if t.elapsed() > Duration::from_secs(170) {
                return;
            }
            match s.peek(&mut [0]) {
                Ok(0) => return,
                Err(e)
                    if !matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return
                }
                _ => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        if let Some(d) = &one {
            let old = row.peer.psk;
            let Ok(true) = edit(dir, |b| {
                let n = b.len();
                b.retain(|r| !(r.waiting() && r.peer.psk == old));
                b.len() < n
            }) else {
                return;
            };
            match admit(
                d,
                &row.name,
                Peer {
                    fp,
                    psk: se.fresh.0,
                },
            ) {
                Ok(r) => row = r,
                Err(e) => return no(e.to_string()),
            }
        } else {
            match enrol(dir, &row, fp, se.fresh.0) {
                Some(r) => row = r,
                None => return,
            }
        }
        log(dir, &format!("登録 {} {ip}", row.label()))
    }
    let Some(_l) = seat(&LIVE, 20) else { return };
    let (d, k, one) = (
        one.clone().unwrap_or(dir.to_owned()),
        row.peer.clone(),
        one.is_some(),
    );
    run(s, se, &row.label(), dir, move || {
        load(&d).map_or(true, |b| {
            b.iter().any(|r| r.peer.fp == k.fp && r.peer.psk == k.psk)
        }) && (!one || commands(&d).is_ok_and(|c| c.contains(&k.fp)))
    });
}
/// 1 つの頼みをしている間の線。始めると「生きている」を送り続け、finish で終わりの番号を伝えて閉じる
pub(crate) struct Work<'a> {
    pub(crate) out: Out,
    pub(crate) end: Arc<AtomicBool>,
    /// 線が切れていた（送れなかった）
    pub(crate) dead: Arc<AtomicBool>,
    pub(crate) who: &'a str,
    pub(crate) dir: &'a Path,
}
impl<'a> Work<'a> {
    fn new(out: Out, who: &'a str, dir: &'a Path) -> Self {
        let end = Arc::new(AtomicBool::new(false));
        let dead = beat(&out, &end);
        Work {
            out,
            end,
            dead,
            who,
            dir,
        }
    }
    pub(crate) fn log(&self, m: &str) {
        let (a, b) = m.split_once(' ').unwrap_or((m, ""));
        log(self.dir, &format!("{a} {} {b}", self.who))
    }
    /// 誤りの出力として伝える
    pub(crate) fn err(&self, t: &str) {
        put(&self.out, &msg(0x31, t.as_bytes()));
    }
    fn accept(&self) {
        put(&self.out, &[0x33]);
    }
    pub(crate) fn finish(self, code: i32) {
        self.end.store(true, SeqCst);
        put(&self.out, &msg(0x32, &code.to_le_bytes()));
        bye(&self.out)
    }
    /// 相手が受け取るのを待たずに切る
    pub(crate) fn drop(self) {
        self.end.store(true, SeqCst);
        knife(&self.out)()
    }
}
/// 相手から来る、次の 1 通
pub(crate) type Next<'a> = dyn FnMut() -> Option<Up> + Send + 'a;
/// 続けて来る中身だけを取り出す（生きている合図は、空の中身として渡す）
fn data(next: &mut Next) -> Option<Vec<u8>> {
    match next() {
        Some(Up::Data(d)) => Some(d),
        Some(Up::Alive) => Some(vec![]),
        _ => None,
    }
}
/// 頼みを 1 つ受けて、済ませる。ok は、まだ登録が残っているか
pub(crate) fn run(
    s: TcpStream,
    se: Session,
    who: &str,
    dir: &Path,
    ok: impl Fn() -> bool + Send + 'static,
) {
    let Session { tx, mut rx, .. } = se;
    let Ok(mut r) = s.try_clone() else { return };
    let _ = r.set_read_timeout(Some(IDLE));
    let _ = s.set_write_timeout(None);
    let out: Out = Arc::new(Mutex::new((s, tx)));
    if !put(&out, &[0x2f]) {
        return;
    }
    let mut next = move || read(&mut r, &mut rx, 1 << 17).and_then(|m| wire::up(&m));
    let first = loop {
        match next() {
            Some(Up::Alive) => (),
            Some(m) => break m,
            None => return,
        }
    };
    let w = Work::new(out, who, dir);
    if let Up::Open {
        tty,
        cols,
        rows,
        cmd,
    } = first
    {
        return command(w, next, tty, (cols, rows), &cmd, ok);
    }
    guard(&w.out, &w.end, ok);
    if matches!(first, Up::Keep(_) | Up::Kept | Up::Stop(_)) {
        return serve_kept(w, next, first);
    }
    match first {
        Up::Forward => forward_ports(w, &mut next),
        Up::GetAll(p) => folder(w, &p, |w, miss| {
            w.log(&format!("読む（フォルダー） {}", p.escape_debug()));
            let l = tree::scan(&home(&p), miss)?;
            w.accept();
            let to = tree::Post(|d: &[u8]| put(&w.out, &msg(0x30, d)));
            let mut to = std::io::BufWriter::with_capacity(1 << 16, to);
            tree::send(&l, &mut to, miss, &mut |_| ())
        }),
        Up::PutAll { path, leaf } => folder(w, &path, |w, miss| {
            let (a, b) = (path.escape_debug(), leaf.escape_debug());
            w.log(&format!("書く（フォルダー） {a} {b}"));
            w.accept();
            let mut f = tree::Feed::new(|| data(&mut next));
            let to = tree::spot(home(&path), &leaf)?;
            tree::land(&mut f, &to, miss, &mut |_, _| ())
        }),
        Up::Get(p) => {
            w.log(&format!("読む {}", p.escape_debug()));
            let r = give(&w.out, Path::new(&p));
            one_file(w, &p, r)
        }
        Up::Put {
            size,
            mode,
            path,
            leaf,
        } => {
            w.log(&format!("書く {} {size}", path.escape_debug()));
            let r = take(&path, &leaf, size, mode, || data(&mut next));
            one_file(w, &path, r)
        }
        _ => w.drop(),
    }
}
fn one_file(w: Work, path: &str, r: std::io::Result<()>) {
    if let Err(e) = &r {
        w.err(&format!("{path}: {e}\n"))
    }
    w.finish(r.is_err() as i32)
}
/// フォルダーの受け渡し。写せない物は 1 つずつ知らせて続け、1 つでもあれば終わりの番号を 1 にする
fn folder(
    w: Work,
    path: &str,
    go: impl FnOnce(&Work, &mut tree::Miss) -> std::io::Result<tree::Sum>,
) {
    let mut say = |t: String| w.err(&t);
    let mut miss = tree::Miss::new(&mut say);
    let r = go(&w, &mut miss);
    miss.end();
    let n = miss.n;
    let (code, sum) = match r {
        Ok(s) => (
            (n > 0) as i32,
            format!("（ファイル {}・{}）", s.files, tree::size(s.bytes)),
        ),
        Err(e) => {
            w.err(&format!("{}: {}\n", path.escape_debug(), why(&e)));
            (1, String::new())
        }
    };
    w.log(&format!("終わり {code}{sum}"));
    w.finish(code)
}
/// ポートの受け渡し（fwd.rs）。頼む側が閉じるまで続ける
fn forward_ports(w: Work, next: &mut Next) {
    w.log("始め ポートの受け渡し");
    w.accept();
    let o = w.out.clone();
    let x = fwd::Mux::new(Arc::new(move |m| put(&o, m)), true);
    while let Some(m) = next() {
        match m {
            Up::Mux(d) => x.take(&d, |to| w.log(&format!("つなぐ {}", to.escape_debug()))),
            Up::Alive => (),
            _ => break,
        }
    }
    x.close();
    w.drop()
}
/// 相手が受け取り終えて閉じるまで待ってから閉じる（先に閉じると、まだ届いていない分が捨てられることがある）。待つのは 60 秒まで
/// 送る向きだけを先に閉じることはしない。通信に割り込むソフト（AdGuard for Windows の「localhost をフィルタリングする」で確認）があると、閉じた合図の扱いが壊れて残りが捨てられることがある
pub(crate) fn bye(out: &Out) {
    let Ok(Ok(mut s)) = out.lock().map(|g| g.0.try_clone()) else {
        return;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
    let (t, mut b) = (Instant::now(), [0; 4096]);
    while t.elapsed() < Duration::from_secs(60) {
        match s.read(&mut b) {
            Ok(0) => break,
            Err(e)
                if !matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                break
            }
            _ => (),
        }
    }
    let _ = s.shutdown(Shutdown::Both);
}
/// 「~/」は家のフォルダ、頭の無い場所も家のフォルダから
pub(crate) fn home(p: &str) -> PathBuf {
    let h = PathBuf::from(
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default(),
    );
    h.join(
        p.strip_prefix("~/")
            .or(if cfg!(windows) {
                p.strip_prefix("~\\")
            } else {
                None
            })
            .unwrap_or(if p == "~" { "" } else { p }),
    )
}
pub(crate) fn give(out: &Out, p: &Path) -> std::io::Result<()> {
    let p = home(&p.to_string_lossy());
    if p.is_dir() {
        return Err(std::io::Error::other(
            "フォルダーです。tsh cp -r で写せます",
        ));
    }
    let m = fs::metadata(&p).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            std::io::Error::other("ファイルがありません")
        } else {
            e
        }
    })?;
    if !m.is_file() {
        return Err(std::io::Error::other("ふつうのファイルではありません"));
    }
    let mut f = fs::File::open(p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        put(
            out,
            &msg(0x34, &(m.permissions().mode() & 0o777).to_le_bytes()),
        );
    }
    let mut b = vec![0; 65536];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            return Ok(());
        }
        if !put(out, &msg(0x30, &b[..n])) {
            return Err(std::io::Error::other("線が切れました"));
        }
    }
}
/// 途中で切れても半端な物が残らないよう、別の名前で書いてから入れ替える
pub(crate) fn take(
    path: &str,
    leaf: &str,
    size: u64,
    mode: u32,
    mut next: impl FnMut() -> Option<Vec<u8>>,
) -> std::io::Result<()> {
    let mut p = home(path);
    if p.is_dir() {
        let l = Path::new(leaf)
            .file_name()
            .ok_or_else(|| std::io::Error::other("名前が変です"))?;
        p.push(l)
    }
    let t = p.with_file_name(tree::temp(0));
    let mut go = || {
        let mut f = half::new(&t)?;
        let mut n = 0;
        while n < size {
            let d = next().ok_or_else(|| std::io::Error::other("最後まで届きませんでした"))?;
            n += d.len() as u64;
            f.write_all(&d)?
        }
        if n != size {
            return Err(std::io::Error::other("大きさが合いません"));
        }
        f.sync_all()?;
        drop(f);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&t, fs::Permissions::from_mode(mode & 0o777))?
        }
        #[cfg(windows)]
        let _ = mode;
        fs::rename(&t, &p)
    };
    let r = go();
    if r.is_err() {
        half::drop(&t)
    } else {
        half::done(&t)
    }
    r
}

/// この機械の画面を見せる係（../host）を、別のプロセスで起こしておく。画面の係は自分の権限を減らすので、命令を動かすこちらとは混ぜない。終わったら起こし直す（続けてだめなら、間をのばす）
pub(crate) fn desk(d: &Path, at: &str) -> Result<(), E> {
    let exe = std::env::current_exe()?;
    let (d, at) = (d.to_owned(), at.to_owned());
    let go = move || {
        let mut c = Command::new(&exe);
        c.args(["--desk", "--child", "--text", "--listen", &at, "--data"])
            .arg(tsunagu_host::data())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c.spawn()
    };
    let first = go()?;
    std::thread::spawn(move || {
        let mut p = Some(first);
        let (mut n, mut was) = (0u32, String::new());
        loop {
            let t = Instant::now();
            let why = match p.take() {
                None => "起こせません".into(),
                Some(mut p) => {
                    let hold = p.stdin.take();
                    let last = Arc::new(Mutex::new(String::new()));
                    let ts: Vec<_> = [
                        p.stdout.take().map(|x| Box::new(x) as Box<dyn Read + Send>),
                        p.stderr.take().map(|x| Box::new(x) as Box<dyn Read + Send>),
                    ]
                    .into_iter()
                    .flatten()
                    .map(|r| {
                        let l = last.clone();
                        std::thread::spawn(move || {
                            for x in std::io::BufReader::new(r)
                                .split(b'\n')
                                .map_while(Result::ok)
                            {
                                let x = String::from_utf8_lossy(&x).trim().to_owned();
                                if !x.is_empty() {
                                    *l.lock().unwrap() = x.chars().take(300).collect()
                                }
                            }
                        })
                    })
                    .collect();
                    let r = p.wait();
                    drop(hold);
                    for t in ts {
                        let _ = t.join();
                    }
                    let l = last.lock().unwrap().clone();
                    if l.is_empty() {
                        r.map_or("？".into(), |r| r.to_string())
                    } else {
                        l
                    }
                }
            };
            n = if t.elapsed() < Duration::from_secs(30) {
                n + 1
            } else {
                0
            };
            if n == 0 {
                was.clear() // 長く動いたあとなら、前と同じわけでも書く
            }
            if why != was {
                log(&d, &format!("画面の係が終わった: {why}"));
                eprintln!("画面の係が終わりました: {why}");
                was = why
            }
            std::thread::sleep(Duration::from_secs(match n {
                0..=2 => 5,
                3..=9 => 30,
                _ => 300,
            }));
            p = go().ok()
        }
    });
    Ok(())
}
