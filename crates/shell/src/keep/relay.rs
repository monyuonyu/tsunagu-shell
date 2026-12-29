//! 中継（待つ側）: 番人を起こし、頼む側とつなぐ。番人が居なくなっていれば、記録から渡す
use super::{
    guard::{begin_with, piece},
    log::Log,
    *,
};

pub(crate) fn serve_kept(w: Work, mut next: impl FnMut() -> Option<Up> + Send + 'static, up: Up) {
    match up {
        Up::Kept => {
            let t = table(&root(w.dir));
            put(&w.out, &[0x33]);
            put(&w.out, &msg(0x30, t.as_bytes()));
            w.finish(0)
        }
        Up::Stop(n) => {
            w.log(&format!("止める 残る命令 {n}"));
            let r = halt(&root(w.dir).join(&n), &n);
            put(&w.out, &[0x33]);
            if let Err(e) = &r {
                w.err(&format!("{e}\n"))
            }
            w.finish(r.is_err() as i32)
        }
        Up::Keep(k) => {
            // 頼む側から来る物は別の糸で受け、番人につながっていれば渡す
            let line: Arc<Mutex<Option<TcpStream>>> = Arc::default();
            let (l, cut) = (line.clone(), knife(&w.out));
            let (gone, end) = (Arc::new(AtomicBool::new(false)), w.end.clone());
            let g = gone.clone();
            std::thread::spawn(move || {
                while let Some(m) = next() {
                    let m = match m {
                        Up::Data(d) => msg(0x21, &d),
                        Up::Size(c, r) => wire::size(c, r),
                        Up::Alive | Up::Eof => continue,
                        _ => break,
                    };
                    // 書く口は写しを使う（命令が読まずに詰まっても、錠を持ったままにしない）
                    let s = l.lock().unwrap().as_ref().and_then(|s| s.try_clone().ok());
                    if let Some(mut s) = s {
                        send(&mut s, &m);
                    }
                }
                g.store(true, SeqCst);
                if let Some(s) = &*l.lock().unwrap() {
                    let _ = s.shutdown(Shutdown::Both);
                }
                if !end.load(SeqCst) {
                    cut()
                }
            });
            match attach(&w, &k, &line, &gone) {
                Ok(Some(c)) => w.finish(c),
                Ok(None) => w.drop(),
                Err(e) => {
                    w.err(&format!("{e}\n"));
                    w.finish(255)
                }
            }
        }
        _ => w.drop(),
    }
}
/// 終わりまで見せたら番号、相手が離れたら None
fn attach(
    w: &Work,
    k: &wire::Keep,
    line: &Mutex<Option<TcpStream>>,
    gone: &AtomicBool,
) -> Result<Option<i32>, E> {
    let d = root(w.dir).join(&k.name);
    let (n, mut at) = (&k.name, k.at);
    let old = About::read(&d).map(|a| (a, state(&d)));
    if at != FRESH {
        // つなぎ直し。新しく始めることはしない
        old.as_ref()
            .ok_or(format!("残る命令「{n}」は、もうありません"))?;
    } else {
        match &old {
            Some((_, State::Live)) if !k.cmd.is_empty() => {
                return Err(format!(
                    "「{n}」は、もう動いています。見るには --keep {n}、止めるには --stop {n}"
                )
                .into())
            }
            Some((_, State::Live)) => (),
            // 終わった命令の結果は、見るだけ。終わった端末は、新しく入り直す
            Some((a, _)) if k.cmd.is_empty() && !a.cmd.is_empty() => (),
            _ => start(w, k, &d)?,
        }
    }
    w.log(&format!("見る 残る命令 {n}"));
    let mut greeted = false;
    loop {
        let now = state(&d);
        let a = About::read(&d).ok_or(format!("残る命令「{n}」は、もうありません"))?;
        if now == State::Live {
            let Some(mut s) = reach(&d) else {
                // 起きたばかりか、いま終わったところ
                if gone.load(SeqCst) {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(30));
                continue;
            };
            let (c, r) = (k.cols.to_le_bytes(), k.rows.to_le_bytes());
            let mut m = pass(&d).ok_or("番人の合言葉を読めません")?.1.to_vec();
            m.extend([&[0x29][..], &c, &r, &at.to_le_bytes()].concat());
            *line.lock().unwrap() = Some(s.try_clone()?);
            if !send(&mut s, &m) {
                continue;
            }
            while let Some(m) = recv(&mut s) {
                match m[..] {
                    [0x32, ref c @ ..] if c.len() == 4 => {
                        *line.lock().unwrap() = None;
                        return Ok(Some(i32::from_le_bytes(c.try_into()?)));
                    }
                    [0x33] if greeted => continue,
                    [0x33] => greeted = true,
                    [0x35, ref p @ ..] if p.len() >= 9 => {
                        at = u64::from_le_bytes(p[..8].try_into()?)
                    }
                    _ => (),
                }
                if !put(&w.out, &m) {
                    break;
                }
            }
            *line.lock().unwrap() = None;
            let _ = s.shutdown(Shutdown::Both);
            if gone.load(SeqCst) || w.dead.load(SeqCst) {
                return Ok(None);
            }
            // 番人が居なくなった。残りは記録から
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        let mut l = Log::open(&d.join("log"))?;
        let (p, lost) = l.start(at, a.tty);
        if !begin_with(&mut |m| put(&w.out, m), p, false, lost) {
            return Ok(None);
        }
        at = p;
        while let Some(p) = l.read(at) {
            at = p.0;
            if !put(&w.out, &piece(p, a.tty)) {
                return Ok(None);
            }
        }
        return match now {
            State::Done(c) => Ok(Some(c)),
            _ => Err(format!(
                "残る命令「{n}」は、途中で消えました（機械の電源が切れたか、番人が止められました）"
            )
            .into()),
        };
    }
}
/// 新しく始める。番人が口を開くまで待つ
fn start(w: &Work, k: &wire::Keep, d: &Path) -> Result<(), E> {
    let r = root(w.dir);
    fs::create_dir_all(&r)?;
    sweep(&r);
    if d.exists() {
        fs::remove_dir_all(d).map_err(|e| format!("前の記録を消せません（{e}）"))?
    }
    // 同じ名前で同時に始められるのは 1 人だけ
    fs::create_dir(d).map_err(|e| format!("「{}」を始められません（{e}）", k.name))?;
    let a = About {
        since: now(),
        tty: k.tty,
        size: (k.cols, k.rows),
        who: w.who.into(),
        cmd: k.cmd.clone(),
    };
    a.write(d)?;
    let what: String = k
        .cmd
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    w.log(&format!("始め 残る命令 {} {what}", k.name));
    let mut c = Command::new(program(&r)?);
    c.arg("--keeper")
        .arg(d)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut kid = pty::apart(&mut c).map_err(|e| format!("番人を起こせません（{e}）"))?;
    let t = Instant::now();
    loop {
        // 早く終わる命令は、口を開く前に終わりの番号が残る
        if d.join("port").exists() || d.join("end").exists() {
            std::thread::spawn(move || kid.wait());
            return Ok(());
        }
        if let Some(c) = kid.try_wait()? {
            return Err(format!("番人が始められませんでした（{c}）").into());
        }
        if t.elapsed() > Duration::from_secs(20) {
            return Err("番人が答えません".into());
        }
        std::thread::sleep(Duration::from_millis(10))
    }
}
/// 番人の実行ファイル。Windows では、動いている exe は入れ替えられないので、写しを使う
fn program(r: &Path) -> Result<PathBuf, E> {
    let me = std::env::current_exe()?;
    if cfg!(unix) {
        return Ok(me);
    }
    let m = fs::metadata(&me)?;
    let t = m
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    // 呼び名と重ならないよう、終わりに点（呼び名には使えない）を付けられないので、頭を「-」に
    let bin = r.join("-bin");
    let p = bin.join(format!("tsh-keep-{:x}-{t:x}.exe", m.len()));
    if !p.exists() {
        fs::create_dir_all(&bin)?;
        for f in fs::read_dir(&bin)?.flatten() {
            let _ = fs::remove_file(f.path()); // 前の版。使っている物は消えずに残る
        }
        let n = bin.join(format!("new-{}", std::process::id()));
        fs::copy(&me, &n)?;
        fs::rename(&n, &p)?
    }
    Ok(p)
}
fn pass(d: &Path) -> Option<(u16, [u8; 32])> {
    let t = fs::read_to_string(d.join("port")).ok()?;
    let (p, h) = t.trim().split_once(' ')?;
    let mut k = [0; 32];
    if h.len() != 64 || !h.is_ascii() {
        return None;
    }
    for (i, b) in k.iter_mut().enumerate() {
        *b = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok()?
    }
    Some((p.parse().ok()?, k))
}
fn reach(d: &Path) -> Option<TcpStream> {
    let s = TcpStream::connect(("127.0.0.1", pass(d)?.0)).ok()?;
    let _ = s.set_nodelay(true);
    Some(s)
}
/// 動いていれば止め、終わっていれば記録を消す
fn halt(d: &Path, n: &str) -> Result<(), E> {
    if !d.is_dir() {
        return Err(format!("残る命令「{n}」はありません").into());
    }
    if state(d) == State::Live {
        let (mut s, k) = (
            reach(d).ok_or("番人につながりません")?,
            pass(d).ok_or("番人の合言葉を読めません")?.1,
        );
        send(&mut s, &[&k[..], &[0x2b]].concat());
        let _ = s.read(&mut [0]); // 止まったら閉じられる
        let t = Instant::now();
        while state(d) == State::Live {
            if t.elapsed() > Duration::from_secs(5) {
                return Err("止まりません".into());
            }
            std::thread::sleep(Duration::from_millis(50))
        }
    }
    let t = Instant::now();
    // 番人が居なくなるまで、記録は消せない（Windows）
    while let Err(e) = fs::remove_dir_all(d) {
        if t.elapsed() > Duration::from_secs(25) {
            return Err(format!("止めましたが、記録を消せません（{e}）").into());
        }
        std::thread::sleep(Duration::from_millis(100))
    }
    Ok(())
}
fn each(r: &Path) -> Vec<(String, PathBuf, About, State)> {
    let mut v: Vec<_> = fs::read_dir(r)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok().filter(|n| named(n))?;
            let a = About::read(&e.path())?;
            let s = state(&e.path());
            Some((n, e.path(), a, s))
        })
        .collect();
    v.sort_by_key(|x| x.2.since);
    v
}
/// 終わって 7 日たった記録を消す
fn sweep(r: &Path) {
    for (_, d, a, s) in each(r) {
        if s == State::Live {
            continue;
        }
        // 終わった端末には、見る物が無い
        let long = if a.cmd.is_empty() && s != State::Lost {
            3600
        } else {
            7 * 86400
        };
        let at = fs::metadata(d.join("end")).or_else(|_| fs::metadata(d.join("about")));
        let age = at.ok().and_then(|m| m.modified().ok()?.elapsed().ok());
        if age.is_some_and(|t| t > Duration::from_secs(long)) {
            let _ = fs::remove_dir_all(d);
        }
    }
}
fn table(r: &Path) -> String {
    let mut v = each(r);
    // exit で終えた端末は、もう無いのと同じ
    v.retain(|x| !x.2.cmd.is_empty() || !matches!(x.3, State::Done(_)));
    if v.is_empty() {
        return "残る命令はありません\n".into();
    }
    v.iter()
        .map(|(n, _, a, s)| {
            let s = match s {
                State::Live => "動いている".into(),
                State::Done(c) => format!("終わった（{c}）"),
                State::Lost => "途中で消えた".into(),
            };
            let m = now().saturating_sub(a.since) / 60;
            let t = match m {
                0..60 => format!("{m} 分前"),
                60..2880 => format!("{} 時間前", m / 60),
                _ => format!("{} 日前", m / 1440),
            };
            let c = a.cmd.lines().next().unwrap_or("");
            let c: String = c.chars().filter(|c| !c.is_control()).take(80).collect();
            let c = if a.cmd.is_empty() { "（端末）" } else { &c };
            format!("{n}\t{s}\t{t}\t{c}\n")
        })
        .collect()
}
