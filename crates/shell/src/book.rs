//! 行き先の一覧と登録。一覧は 1 行＝名前・番地・相手の指紋・合言葉
use super::*;

/// 命令の行き先。画面の番号（7411）で覚えた相手には、命令の番号（7412）でつなぐ。views はその逆
pub(crate) fn hosts(dir: &Path) -> Result<Vec<(String, String, Peer)>, E> {
    Ok(port(lines(dir)?, ":7411", ":7412"))
}
pub(crate) fn views(dir: &Path) -> Result<Vec<(String, String, Peer)>, E> {
    Ok(port(lines(dir)?, ":7412", ":7411"))
}
/// 一覧の窓に並べる物。命令を打つための短い呼び名（同じ相手に付けた「Windows」と「win」のような組の、短い方）は並べない
pub fn cards(dir: &Path) -> Result<Vec<(String, String, Peer)>, E> {
    let v = views(dir)?;
    Ok(v.iter()
        .filter(|x| {
            !v.iter().any(|y| {
                y.1 == x.1
                    && y.2.fp == x.2.fp
                    && y.0.len() > x.0.len()
                    && y.0.to_lowercase().starts_with(&x.0.to_lowercase())
                    && !y.0[x.0.len()..].starts_with(' ')
            })
        })
        .cloned()
        .collect())
}
pub(crate) fn port(
    mut h: Vec<(String, String, Peer)>,
    a: &str,
    b: &str,
) -> Vec<(String, String, Peer)> {
    for x in &mut h {
        if let Some(t) = x.1.strip_suffix(a) {
            x.1 = format!("{t}{b}")
        }
    }
    h
}
/// 前は画面の相手を screen/ に別に覚えていた。1 つに移す（名前が同じで中身が違えば、名前に印を付けて両方残す）
pub(crate) fn fold(dir: &Path) -> Result<(), E> {
    let s = dir.join("screen");
    let f = s.join("hosts.txt");
    if !f.exists() {
        return Ok(());
    }
    let old = lines(&s)?;
    let _l = lock(dir)?;
    let mut h = lines(dir)?;
    for x in old {
        if h.iter()
            .any(|y| y.2.fp == x.2.fp && y.2.psk == x.2.psk && y.0 == x.0)
        {
            continue;
        }
        let n = if h.iter().any(|y| y.0 == x.0) {
            format!("{}（画面）", x.0)
        } else {
            x.0
        };
        h.push((n, x.1, x.2))
    }
    write_lines(dir, &h)?;
    fs::rename(&f, s.join("hosts.old"))?;
    Ok(())
}
pub(crate) fn write_lines(dir: &Path, h: &[(String, String, Peer)]) -> Result<(), E> {
    Ok(save(
        &dir.join("hosts.txt"),
        h.iter()
            .map(|(n, a, p)| format!("{n}\t{a}\t{}\t{}\n", hex(&p.fp), hex(&p.psk)))
            .collect::<String>()
            .as_bytes(),
    )?)
}
pub(crate) fn lines(dir: &Path) -> Result<Vec<(String, String, Peer)>, E> {
    let d = slurp(&dir.join("hosts.txt"))?.unwrap_or_default();
    String::from_utf8(d)?
        .lines()
        .map(|l| {
            let v: Vec<_> = l.split('\t').collect();
            (|| {
                Some((
                    v.first()?.to_string(),
                    v.get(1)?.to_string(),
                    Peer {
                        fp: unhex(v.get(2)?)?,
                        psk: unhex(v.get(3)?)?,
                    },
                ))
            })()
            .ok_or_else(|| "hosts.txt が壊れています".into())
        })
        .collect()
}
pub(crate) fn dial(dir: &Path, at: &str, p: &Peer) -> Result<(TcpStream, Session), E> {
    use std::net::ToSocketAddrs;
    let l = at
        .to_socket_addrs()
        .map_err(|e| format!("番地「{at}」が分かりません（{e}）"))?;
    let mut s = Err("番地が分かりません".to_string());
    for a in l {
        s = TcpStream::connect_timeout(&a, Duration::from_secs(8))
            .map_err(|e| format!("相手に届きません（{e}）"));
        if s.is_ok() {
            break;
        }
    }
    let mut s = s?;
    let me = identity(dir)?;
    let se = connect(&mut s, &me, p).ok_or("断られました。登録が無いか、時計がずれています")?;
    Ok((s, se))
}
/// 同じ機械を、画面の番号と命令の番号の両方で覚えようとしたとき、鍵が同じなら 1 行で足りる（番号は読み替える）。鍵が違えば（登録が 2 つの、前の形の相手）、もう一方を消さずに断る
pub(crate) fn keep(dir: &Path, name: &str, at: &str, p: Peer) -> Result<(), E> {
    let _l = lock(dir)?;
    let mut h = lines(dir)?;
    let site = |a: &str| a.rsplit_once(':').map(|x| (x.0.to_owned(), x.1.to_owned()));
    if let (Some(x), Some(b)) = (h.iter().find(|x| x.0 == name && x.2.fp != p.fp), site(at)) {
        if site(&x.1).is_some_and(|a| a.0 == b.0 && a.1 != b.1) {
            return Err(format!("「{name}」は、同じ機械の {} で、別の鍵で覚えています。その機械で tsh --share をして登録を 1 つにするか、別の名前を付けてください", x.1).into());
        }
    }
    h.retain(|x| x.0 != name);
    h.push((name.into(), at.into(), p));
    write_lines(dir, &h)
}
pub(crate) fn add(dir: &Path, name: &str, at: &str, key: Option<String>) -> Result<i32, E> {
    proper(name, at, 7412)?;
    let c = match key {
        Some(k) => k,
        None => {
            if std::io::stdin().is_terminal() {
                eprint!("相手の鍵（tsh1 で始まる 1 行）か、登録のコード: ")
            }
            let mut c = String::new();
            std::io::stdin().lock().read_line(&mut c)?;
            c
        }
    };
    if c.trim_start().starts_with("tsh1") {
        let me = identity(dir)?;
        let p = me.with(&unline(&c)?).ok_or("その鍵は使えません")?;
        keep(dir, name, at, p)?;
        eprintln!("覚えました。相手の機械で、次の 1 行を許してください（見られてもよい鍵です）\n  tsh --allow {} '{}'", host(), key_line(&me, &host()));
        return Ok(0);
    }
    let d = unb64(c.trim())
        .filter(|d| d.len() == 64)
        .ok_or("コードが壊れています")?;
    let p = Peer {
        fp: d[..32].try_into()?,
        psk: d[32..].try_into()?,
    };
    let (mut s, se) = dial(dir, at, &p)?;
    eprintln!(
        "こちらの番号は {} です。相手の機械で、この番号を打ってください（3 分まで待ちます）",
        number(&identity(dir)?.fp())
    );
    s.set_read_timeout(Some(Duration::from_secs(175)))?;
    let Session { mut rx, fresh, .. } = se;
    read(&mut s, &mut rx, 64).ok_or("登録されませんでした")?;
    keep(
        dir,
        name,
        at,
        Peer {
            fp: p.fp,
            psk: fresh.0,
        },
    )?;
    eprintln!("登録しました。「tsh {name}」で入れます");
    Ok(0)
}

/// 相手の鍵を覚える（入れ物は to、この機械の鍵は dir の物）
/// 番号の無い番地に番号を付ける。IPv6 には括弧も付ける
pub fn spell(at: &str, port: u16) -> String {
    let t = at.trim();
    let bare = t.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{bare}]:{port}")
    } else if t
        .rsplit_once(':')
        .is_some_and(|x| x.1.parse::<u16>().is_ok())
    {
        t.into()
    } else {
        format!("{t}:{port}")
    }
}
/// 名前と番地が使えるか（登録の口はどれも、ここを通す）
pub(crate) fn proper(name: &str, at: &str, port: u16) -> Result<(), E> {
    if name.contains([':', '/', '\\', '\t', '\n'])
        || matches!(name, "" | "cp")
        || name.starts_with('-')
        || name.trim() != name
    {
        return Err("その名前は使えません".into());
    }
    let ok = at.rsplit_once(':').is_some_and(|(h, p)| {
        !h.is_empty()
            && !h.contains([' ', '\t', '\n'])
            && p.parse::<u16>().is_ok_and(|p| p > 0)
            && (!h.contains(':') || h.starts_with('[') && h.ends_with(']'))
    });
    if ok {
        Ok(())
    } else {
        Err(
            format!("番地は 192.168.1.10:{port} の形で書いてください（IPv6 は [番地]:番号）")
                .into(),
        )
    }
}
pub(crate) fn note(dir: &Path, name: &str, at: &str, key: &str) -> Result<(), E> {
    proper(name, at, 7411)?;
    let p = identity(dir)?
        .with(&unline(key)?)
        .ok_or("その鍵は使えません")?;
    keep(dir, name, at, p)
}
pub(crate) fn forget(to: &Path, name: &str) -> Result<(), E> {
    let _l = lock(to)?;
    let mut h = lines(to)?;
    h.retain(|x| x.0 != name);
    write_lines(to, &h)
}
