//! ファイルとフォルダーを写す
use super::*;

/// Windows の「C:\…」は、相手の名前ではなく手元の場所
pub(crate) fn drive(a: &str, b: &str) -> bool {
    cfg!(windows)
        && a.len() == 1
        && a.as_bytes()[0].is_ascii_alphabetic()
        && b.starts_with(['/', '\\'])
}
pub(crate) fn far(s: &str) -> Option<(String, String)> {
    s.split_once(':')
        .filter(|x| !x.0.contains(['/', '\\']) && !drive(x.0, x.1))
        .map(|x| (x.0.to_owned(), x.1.to_owned()))
}
pub(crate) fn cp(dir: &Path, a: &str, b: &str) -> Result<i32, E> {
    half::watch();
    let leaf = |s: &str| {
        s.rsplit(['/', '\\'])
            .next()
            .filter(|x| !x.is_empty())
            .map(|x| x.to_owned())
            .ok_or("ファイルの名前がありません")
    };
    match (far(a), far(b)) {
        (None, Some((h, p))) => {
            if Path::new(a).is_dir() {
                return Err("フォルダーです。tsh cp -r で写せます".into());
            }
            let f = fs::File::open(a)?;
            let m = f.metadata()?;
            if !m.is_file() {
                return Err("ファイルではありません".into());
            }
            #[cfg(unix)]
            let mode = {
                use std::os::unix::fs::PermissionsExt;
                m.permissions().mode() & 0o777
            };
            #[cfg(windows)]
            let mode = 0o644;
            call(
                dir,
                &h,
                &wire::put(m.len(), mode, &p, &leaf(a)?),
                false,
                Some(Box::new(f.take(m.len()))),
                &mut std::io::sink(),
            )
        }
        (Some((h, p)), None) => {
            let mut to = PathBuf::from(b);
            if to.is_dir() {
                to.push(leaf(&p)?)
            }
            let t = to.with_file_name(tree::temp(0));
            if b.ends_with('/') && !Path::new(b).is_dir() {
                return Err(format!("{b} というフォルダーがありません").into());
            }
            let mut f = half::new(&t).map_err(|e| format!("{}: {e}", to.display()))?;
            let r = call(dir, &h, &msg(0x25, p.as_bytes()), false, None, &mut f);
            let r = r.and_then(|c| {
                if c == 0 {
                    f.sync_all()?;
                    drop(f);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let m = MODE.load(SeqCst);
                        if m != 0 {
                            fs::set_permissions(&t, fs::Permissions::from_mode(m))?
                        }
                    }
                    fs::rename(&t, &to).map_err(|e| format!("{}: {e}", to.display()))?;
                    half::done(&t)
                }
                Ok(c)
            });
            if !matches!(r, Ok(0)) {
                half::drop(&t)
            }
            r
        }
        _ => Err("元と先の片方だけを「名前:場所」にしてください".into()),
    }
}
/// 流れが途中で終わったときの英語の誤りを、読める言葉にする
pub(crate) fn why(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::UnexpectedEof {
        "最後まで届きませんでした".into()
    } else {
        e.to_string()
    }
}
/// フォルダーごと写す（tree.rs）。今ある物には足し、同じ名前のファイルは入れ替え、ほかは消さない。写せない物があれば知らせて、終わりの番号を 1 にする
pub(crate) fn cpr(dir: &Path, a: &str, b: &str) -> Result<i32, E> {
    half::watch();
    let show = std::io::stderr().is_terminal();
    let mut last = Instant::now();
    let mut bar = move |s: tree::Sum, all: tree::Sum| {
        if show && last.elapsed() > Duration::from_millis(200) {
            last = Instant::now();
            eprint!(
                "{:<60}\r",
                format!(
                    "  ファイル {}/{}　{} / {}",
                    s.files,
                    all.files,
                    tree::size(s.bytes),
                    tree::size(all.bytes)
                )
            )
        }
    };
    let mut say = |t: String| eprint!("{t}");
    let done = move |c: i32, n: usize, s: tree::Sum| {
        if show {
            eprint!("{:<60}\r", "")
        }
        if c == 0 && n == 0 {
            eprintln!(
                "写しました（ファイル {}・フォルダー {}・{}）",
                s.files,
                s.dirs,
                tree::size(s.bytes)
            );
            0
        } else {
            eprintln!("写せなかった物があります");
            c.max(1)
        }
    };
    match (far(a), far(b)) {
        (None, Some((h, p))) => {
            let src = PathBuf::from(a);
            let leaf = match src.file_name() {
                Some(n) => n.to_owned(),
                None => src
                    .canonicalize()?
                    .file_name()
                    .ok_or("フォルダーの名前がありません")?
                    .to_owned(),
            };
            let leaf = leaf.to_str().ok_or("名前の文字が送れません")?.to_owned();
            let mut miss = tree::Miss::new(&mut say);
            let l = tree::scan(&src, &mut miss).map_err(|e| format!("{a}: {e}"))?;
            let n0 = miss.n;
            let (pr, pw) = std::io::pipe()?;
            let t = std::thread::spawn(move || {
                let mut say = |t: String| eprint!("{t}");
                let mut miss = tree::Miss::new(&mut say);
                let all = l.sum;
                let r = tree::send(
                    &l,
                    &mut std::io::BufWriter::with_capacity(1 << 16, pw),
                    &mut miss,
                    &mut |s| bar(s, all),
                );
                miss.end();
                (r, miss.n)
            });
            miss.end();
            let c = call(
                dir,
                &h,
                &[&[0x27][..], p.as_bytes(), b"\0", leaf.as_bytes()].concat(),
                false,
                Some(Box::new(pr)),
                &mut std::io::sink(),
            )?;
            if c != 0 {
                return Ok(done(c, 0, tree::Sum::default()));
            }
            let (r, n) = t.join().map_err(|_| "送れませんでした")?;
            Ok(done(c, n0 + n, r?))
        }
        (Some((h, p)), None) => {
            let leaf = p
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .filter(|x| !matches!(*x, "" | "." | ".." | "~"))
                .ok_or("もらうフォルダーの名前を書いてください")?;
            let to = tree::spot(PathBuf::from(b), leaf)?;
            let (pr, mut pw) = std::io::pipe()?; // 置く名前はこちらで決める（相手の言う名前には従わない）
            let t = std::thread::spawn(move || {
                let mut say = |t: String| eprint!("{t}");
                let mut miss = tree::Miss::new(&mut say);
                let r = tree::land(
                    &mut std::io::BufReader::with_capacity(1 << 16, pr),
                    &to,
                    &mut miss,
                    &mut bar,
                );
                miss.end();
                (r, miss.n)
            });
            let c = call(dir, &h, &msg(0x28, p.as_bytes()), false, None, &mut pw);
            drop(pw);
            let (r, n) = t.join().map_err(|_| "受け取れませんでした")?;
            match (r, c) {
                (Ok(s), Ok(c)) => Ok(done(c, n, s)),
                (Err(e), Ok(c)) if c != 0 && e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    Ok(done(c, n, tree::Sum::default()))
                }
                (Err(e), c) if e.kind() != std::io::ErrorKind::UnexpectedEof || c.is_ok() => {
                    Err(format!("{b}: {}", why(&e)).into())
                }
                (_, Err(e)) => Err(e),
                (Err(e), _) => Err(why(&e).into()),
            }
        }
        _ => Err("元と先の片方だけを「名前:場所」にしてください".into()),
    }
}
