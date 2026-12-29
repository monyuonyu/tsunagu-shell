//! 待ち受けを始める（tsh --serve 番地:番号 …）
use super::*;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

const HOW: &str = "書き方: tsh --serve 番地:番号 [--limited] [--web 番地:番号 証明書.pem 鍵.pem [--show] [--screen この機械の中の番地:番号]]";
/// --serve の後ろの指定
struct Opt<'a> {
    /// ブラウザの受け付け（番地・証明書・鍵）
    web: Option<(&'a str, PathBuf, PathBuf)>,
    /// この機械の画面の係の番地
    screen: &'a str,
    /// 画面の係も起こす
    show: bool,
    /// 管理者の権限を捨てる（Windows）。ふだんは、起こされたときの権限のまま
    #[cfg_attr(not(windows), allow(dead_code))]
    low: bool,
}
impl<'a> Opt<'a> {
    fn read(mut o: &[&'a str]) -> Result<Self, E> {
        let mut r = Opt {
            web: None,
            screen: "127.0.0.1:7411",
            show: false,
            low: false,
        };
        while !o.is_empty() {
            o = match o {
                ["--limited", x @ ..] => {
                    r.low = true;
                    x
                }
                ["--humbled", x @ ..] => x, // 権限を捨てて起こし直した、という印
                ["--show", x @ ..] => {
                    r.show = true;
                    x
                }
                ["--web", at, cert, key, x @ ..] => {
                    r.web = Some((at, cert.into(), key.into()));
                    x
                }
                ["--screen", at, x @ ..] => {
                    r.screen = at;
                    x
                }
                _ => return Err(HOW.into()),
            }
        }
        Ok(r)
    }
}
pub(crate) fn listen(sd: &Path, at: &str, o: &[&str]) -> Result<i32, E> {
    let o = Opt::read(o)?;
    begin(sd)?;
    #[cfg(windows)]
    if o.low {
        pty::humble()?
    }
    if let Some(d) = shared_book() {
        load(&d).map_err(|e| format!("名簿を読めません（{e}）。{} を見てください", d.display()))?;
    }
    let l = TcpListener::bind(at)?;
    let screen: SocketAddr = o
        .screen
        .parse()
        .map_err(|_| "--screen は 127.0.0.1:7411 の形で書いてください")?;
    if !screen.ip().is_loopback() {
        return Err("--screen に書けるのは、この機械の中（127.0.0.1）だけです".into());
    }
    if let Some((w, cert, key)) = o.web {
        browsers(
            sd,
            w,
            tsunagu_web::Papers::new(cert, key)?,
            l.local_addr()?,
            screen,
        )?
    }
    if o.show {
        desk(sd, o.screen)?
    }
    let seen = Arc::new(Mutex::new(Seen::since(now())));
    mine(sd)?;
    log(sd, "始めた");
    for s in callers(&l) {
        let (d, k) = (sd.to_owned(), seen.clone());
        std::thread::spawn(move || {
            if let Ok(me) = mine(&d) {
                serve(s, &d, &me, &k)
            }
        });
    }
    Ok(0)
}
/// ブラウザの受け付け。「名前.sh」に来た線は命令へ、ほかは画面の係へ渡す（中身は暗号のまま。だれを通すかは、渡した先で確かめる）
fn browsers(
    sd: &Path,
    at: &str,
    papers: tsunagu_web::Papers,
    mut shell: SocketAddr,
    screen: SocketAddr,
) -> Result<(), E> {
    if shell.ip().is_unspecified() {
        shell.set_ip(match shell.ip() {
            IpAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
            IpAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        })
    }
    let l = TcpListener::bind(at).map_err(|e| format!("{at} で待てません（{e}）"))?;
    log(sd, &format!("ブラウザの受け付けを始めた {at}"));
    std::thread::spawn(move || {
        tsunagu_web::https(l, papers, move |n| {
            let to = if n.ends_with(".sh") { shell } else { screen };
            Some(to.to_string())
        })
    });
    Ok(())
}
