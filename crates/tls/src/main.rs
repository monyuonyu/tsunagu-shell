//! 実験ページを出す小さなサーバー:  tsunagu-tls 番地:番号 証明書.pem 鍵.pem ページ.html
use std::{
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicUsize, Ordering::*},
        Arc,
    },
    time::{Duration, Instant},
};
use tsunagu_net::{Os, Until};
use tsunagu_tls::*;
static N: AtomicUsize = AtomicUsize::new(0);
fn one(s: TcpStream, c: &Cert, page: &[u8]) -> Option<()> {
    let _ = s.set_nodelay(true);
    s.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut t = match Tls::accept(Until::new(&s, Duration::from_secs(8))?, c, &mut Os) {
        Ok(t) => t,
        Err(e) => {
            if std::env::var_os("TLS_LOG").is_some() {
                println!("断った {e:?}")
            }
            return None;
        }
    };
    let t0 = Instant::now();
    let mut b = Vec::new();
    while t0.elapsed() < Duration::from_secs(60) {
        t.inner().end = Instant::now() + Duration::from_secs(10);
        let n = loop {
            if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            if b.len() > 16384 {
                return None;
            }
            let mut x = [0; 4096];
            let n = t.read(&mut x).ok()?;
            if n == 0 {
                t.close();
                return None;
            }
            b.extend_from_slice(&x[..n])
        };
        let h = String::from_utf8_lossy(&b[..n]).into_owned();
        b.drain(..n);
        let mut q = h.split(' ');
        let (m, p) = (q.next()?, q.next()?);
        let (code, d): (_, &[u8]) = match (m, p) {
            ("GET" | "HEAD", "/") => ("200 OK", page),
            ("GET" | "HEAD", _) => ("404 Not Found", b"not found"),
            _ => ("405 Method Not Allowed", b""),
        };
        let mut o = format!("HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nX-Content-Type-Options: nosniff\r\nX-Robots-Tag: noindex\r\n\r\n", d.len()).into_bytes();
        if m != "HEAD" {
            o.extend_from_slice(d)
        }
        t.write_all(&o).ok()?;
        if !matches!(m, "GET" | "HEAD") {
            break;
        }
    }
    t.close();
    let _ = s.shutdown(Shutdown::Write);
    Some(())
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 5 {
        eprintln!("使い方: {} 番地:番号 証明書.pem 鍵.pem ページ.html", a[0]);
        std::process::exit(2)
    }
    let rd = |p: &str| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let c = Arc::new(Cert::load(&rd(&a[2]), &rd(&a[3])).expect("証明書"));
    let p: Arc<[u8]> = rd(&a[4]).into_bytes().into();
    let l = TcpListener::bind(&a[1]).expect("番号が使えない");
    for s in tsunagu_net::callers(&l) {
        if N.fetch_add(1, SeqCst) >= 100 {
            N.fetch_sub(1, SeqCst);
            continue;
        }
        let (c, p) = (c.clone(), p.clone());
        std::thread::spawn(move || {
            struct G;
            impl Drop for G {
                fn drop(&mut self) {
                    N.fetch_sub(1, SeqCst);
                }
            }
            let _g = G;
            one(s, &c, &p);
        });
    }
}
