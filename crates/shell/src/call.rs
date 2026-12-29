//! 頼む側。命令・端末・ポートの受け渡し
use super::*;

/// あだ名か、登録したときの番地（番号は省ける）で探す。鍵を知らない相手にはつながない
pub(crate) fn find(
    h: Vec<(String, String, Peer)>,
    name: &str,
) -> Result<(String, String, Peer), E> {
    if let Some(x) = h.iter().find(|x| x.0 == name) {
        return Ok(x.clone());
    }
    let bare = |a: &str| {
        a.rsplit_once(':')
            .map_or(a, |x| x.0)
            .trim_matches(['[', ']'])
            .to_ascii_lowercase()
    };
    let n = name.to_ascii_lowercase();
    let mut v: Vec<_> = h
        .into_iter()
        .filter(|x| x.1.to_ascii_lowercase() == n || bare(&x.1) == n.trim_matches(['[', ']']))
        .collect();
    v.dedup_by(|a, b| a.1 == b.1 && a.2.fp == b.2.fp);
    match v.len() {
        1 => Ok(v.remove(0)),
        0 => Err(
            format!("「{name}」は登録されていません（tsh --add あだ名 番地:番号 相手の鍵）").into(),
        ),
        _ => Err(format!(
            "「{name}」には行き先がいくつもあります。どれかを選んでください: {}",
            v.iter()
                .map(|x| format!("{}（{}）", x.0, x.1))
                .collect::<Vec<_>>()
                .join("、")
        )
        .into()),
    }
}
/// もらっているファイルの権限（相手が知らせてきたとき。0 なら分からない）
pub(crate) static MODE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub(crate) fn call(
    dir: &Path,
    name: &str,
    first: &[u8],
    tty: bool,
    input: Option<Box<dyn Read + Send>>,
    sink: &mut dyn Write,
) -> Result<i32, E> {
    let (_, at, p) = find(hosts(dir)?, name)?;
    let (s, se) = dial(dir, &at, &p)?;
    let Session { tx, rx, .. } = se;
    let mut rx: Rx = rx;
    let mut r = s.try_clone()?;
    r.set_read_timeout(Some(IDLE))?;
    s.set_write_timeout(None)?;
    let out: Out = Arc::new(Mutex::new((s, tx)));
    let (mut c, mut w) = pty::window();
    let raw = if tty { pty::Raw::new() } else { None };
    if !put(&out, first) {
        return Err("切れました".into());
    }
    let end = Arc::new(AtomicBool::new(false));
    beat(&out, &end);
    if let Some(mut i) = input {
        let o = out.clone();
        std::thread::spawn(move || {
            let mut b = vec![0; 65536];
            loop {
                match i.read(&mut b) {
                    Ok(n @ 1..) => {
                        if !put(&o, &msg(0x21, &b[..n])) {
                            return;
                        }
                    }
                    _ => {
                        put(&o, &[0x23]);
                        return;
                    }
                }
            }
        });
    }
    if tty {
        let (o, e) = (out.clone(), end.clone());
        std::thread::spawn(move || {
            while !e.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(250));
                let n = pty::window();
                if n != (c, w) {
                    (c, w) = n;
                    put(&o, &wire::size(c, w));
                }
            }
        });
    }
    let mut taken = !matches!(first[0], 0x27 | 0x28);
    let code = loop {
        let Some(m) = read(&mut r, &mut rx, MAX) else {
            drop(raw);
            end.store(true, SeqCst);
            return Err(if taken { "線が切れました" } else { "フォルダーを写せませんでした。相手の tsh が古い（v0.4.0 より前）か、線が切れています" }.into());
        };
        match (m[0], m.len()) {
            (0x30, _) => {
                sink.write_all(&m[1..])?;
                sink.flush()?
            }
            (0x31, _) => std::io::stderr().write_all(&m[1..])?,
            (0x32, 5) => break i32::from_le_bytes(m[1..].try_into()?),
            (0x33, _) => taken = true,
            (0x34, 5) => MODE.store(u32::from_le_bytes(m[1..].try_into()?) & 0o777, SeqCst),
            _ => (),
        }
    };
    end.store(true, SeqCst);
    drop(raw);
    Ok(code)
}
/// -L 番号:行き先:番号・-D 番号・-R 相手の番号:手元の行き先:番号。線が切れるか、止められるまで続ける
pub(crate) fn forward(dir: &Path, name: &str, opt: &[&str]) -> Result<i32, E> {
    let mut back = Vec::new();
    let mut ls = Vec::new();
    for o in opt.chunks(2) {
        let (at, to) = match o {
            ["-R", x] => {
                let (a, t) = fwd::spec(x)
                    .ok_or("-R は「相手の番号:手元の行き先:番号」の形で書いてください")?;
                let p = a
                    .strip_prefix("127.0.0.1:")
                    .and_then(|p| p.parse::<u16>().ok())
                    .ok_or("-R で待てるのは、相手の機械の中（127.0.0.1）だけです")?;
                back.push((p, t));
                continue;
            }
            ["-L", x] => {
                let (a, t) = fwd::spec(x).ok_or("-L は「番号:行き先:番号」の形で書いてください")?;
                (a, Some(t))
            }
            ["-D", x] => (
                if x.parse::<u16>().is_ok() {
                    format!("127.0.0.1:{x}")
                } else {
                    x.to_string()
                },
                None,
            ),
            _ => {
                return Err(
                    "使えるのは -L 番号:行き先:番号・-D 番号・-R 相手の番号:行き先:番号 です"
                        .into(),
                )
            }
        };
        ls.push((
            TcpListener::bind(&at).map_err(|e| format!("{at} で待てません（{e}）"))?,
            at,
            to,
        ));
    }
    let (_, at, p) = find(hosts(dir)?, name)?;
    let (s, se) = dial(dir, &at, &p)?;
    let Session { tx, mut rx, .. } = se;
    let mut r = s.try_clone()?;
    r.set_read_timeout(Some(IDLE))?;
    s.set_write_timeout(None)?;
    let out: Out = Arc::new(Mutex::new((s, tx)));
    if !put(&out, &[0x26]) {
        return Err("切れました".into());
    }
    let end = Arc::new(AtomicBool::new(false));
    beat(&out, &end);
    let o = out.clone();
    let x = fwd::Mux::new(Arc::new(move |m| put(&o, m)), false);
    let mut ls = Some(ls);
    while let Some(m) = read(&mut r, &mut rx, MAX) {
        match m[..] {
            [0x33] => {
                for (l, at, to) in ls.take().into_iter().flatten() {
                    eprintln!("{at} → {}", to.as_deref().unwrap_or("SOCKS5"));
                    x.listen(l, to)
                }
                if !back.is_empty() {
                    let (x, b, o) = (x.clone(), std::mem::take(&mut back), out.clone());
                    std::thread::spawn(move || {
                        for (p, t) in b {
                            match x.back(p, &t) {
                                Ok(()) => eprintln!("相手の 127.0.0.1:{p} → {t}"),
                                Err(e) => {
                                    eprintln!("tsh: -R {p}: {e}");
                                    if let Ok(g) = o.lock() {
                                        let _ = g.0.shutdown(Shutdown::Both);
                                    }
                                    return;
                                }
                            }
                        }
                    });
                }
            }
            [0x40..=0x46, ..] => x.take(&m, |_| ()),
            _ => (),
        }
    }
    x.close();
    Err(if ls.is_some() {
        "相手の tsh が古いため、ポートの受け渡しができません"
    } else {
        "線が切れました"
    }
    .into())
}
