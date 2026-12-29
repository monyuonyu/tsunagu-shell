//! ブラウザの受け付け。画面のページを配り、WebSocket の中身（ページと相手の機械のあいだの暗号のまま）を流すだけ。鍵は持たない
//! 使うのは、Caddy の後ろの中継（tsunagu-gate）と、tsh --serve … --web …（自分で HTTPS を受ける。TLS は ../tls）
use std::{
    io::{BufReader, Cursor, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering::*},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime},
};
use tsunagu_net::{Os, Until};
use tsunagu_tls::{Cert, Tls};
fn sha1(d: &[u8]) -> [u8; 20] {
    let mut h = [
        0x67452301u32,
        0xefcdab89,
        0x98badcfe,
        0x10325476,
        0xc3d2e1f0,
    ];
    let mut m = d.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0)
    }
    m.extend_from_slice(&(d.len() as u64 * 8).to_be_bytes());
    for c in m.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(c[4 * i..4 * i + 4].try_into().unwrap())
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1)
        }
        let [mut a, mut b, mut cc, mut dd, mut e] = h;
        for (i, x) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => (b & cc | !b & dd, 0x5a827999),
                1 => (b ^ cc ^ dd, 0x6ed9eba1),
                2 => (b & cc | b & dd | cc & dd, 0x8f1bbcdc),
                _ => (b ^ cc ^ dd, 0xca62c1d6u32),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*x);
            e = dd;
            dd = cc;
            cc = b.rotate_left(30);
            b = a;
            a = t
        }
        for (x, y) in h.iter_mut().zip([a, b, cc, dd, e]) {
            *x = x.wrapping_add(y)
        }
    }
    let mut o = [0; 20];
    for i in 0..5 {
        o[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes())
    }
    o
} // WebSocket の決まりで要るだけ。守りには使わない
fn b64(d: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in d.chunks(3) {
        let v = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() {
                A[(v >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            })
        }
    }
    o
}
const CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' blob: data:; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// 待つ時刻を決められる読み手
pub trait Clock: Read {
    fn end(&mut self, t: Instant);
}
impl Clock for Until {
    fn end(&mut self, t: Instant) {
        self.end = t
    }
}
impl Clock for Tls<Until> {
    fn end(&mut self, t: Instant) {
        self.inner().end = t
    }
}
/// 配るページ（名前と種類）。扉（crates/door）も、この一覧で通すかを決める
const PAGES: [(&str, &str); 10] = [
    ("index.html", "text/html; charset=utf-8"),
    ("app.js", "text/javascript; charset=utf-8"),
    ("term.js", "text/javascript; charset=utf-8"),
    ("cmd.js", "text/javascript; charset=utf-8"),
    ("app.css", "text/css; charset=utf-8"),
    ("core.wasm", "application/wasm"),
    ("icon.png", "image/png"),
    ("icon-512.png", "image/png"),
    ("icon-full.png", "image/png"),
    ("manifest.json", "application/json"),
];
/// 番地の道（/ や /app.js）が、配るページなら、その名前と種類
pub fn page(path: &str) -> Option<(&'static str, &'static str)> {
    let n = match path {
        "/" => "index.html",
        "/index.html" => return None, // 入口は / だけ
        p => p.strip_prefix('/')?,
    };
    PAGES.into_iter().find(|p| p.0 == n)
}
/// 中身。このプログラムに入れてあるので、ページを直したら組み立て直す
fn body(name: &str) -> &'static [u8] {
    match name {
        "index.html" => include_bytes!("../page/index.html"),
        // 書くときは役割ごとに分け、配るときは 1 本につなぐ（名前の見える範囲は 1 つ。並びの順に動く）
        "app.js" => concat!(
            include_str!("../page/app/1-base.js"),
            include_str!("../page/app/2-link.js"),
            include_str!("../page/app/3-film.js"),
            include_str!("../page/app/4-game.js"),
            include_str!("../page/app/5-picture.js"),
            include_str!("../page/app/6-hand.js"),
            include_str!("../page/app/7-key.js"),
            include_str!("../page/app/8-clip.js"),
            include_str!("../page/app/9-start.js"),
        )
        .as_bytes(),
        "app.css" => include_bytes!("../page/app.css"),
        "term.js" => include_bytes!("../page/term.js"),
        "cmd.js" => include_bytes!("../page/cmd.js"),
        "core.wasm" => include_bytes!("../page/core.wasm"),
        "icon.png" => include_bytes!("../page/icon.png"),
        "icon-512.png" => include_bytes!("../page/icon-512.png"),
        "icon-full.png" => include_bytes!("../page/icon-full.png"),
        "manifest.json" => include_bytes!("../page/manifest.json"),
        _ => b"",
    }
}
/// 数を 1 つ借りる。どんな終わり方をしても返る
static N: AtomicUsize = AtomicUsize::new(0);
pub struct Seat;
impl Drop for Seat {
    fn drop(&mut self) {
        N.fetch_sub(1, SeqCst);
    }
}
pub fn seat() -> Option<Seat> {
    let q = N.fetch_add(1, SeqCst);
    let s = Seat;
    (q < 200).then_some(s)
}
static WHO: Mutex<Vec<String>> = Mutex::new(Vec::new());
struct Who(String);
impl Drop for Who {
    fn drop(&mut self) {
        let mut l = WHO.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = l.iter().position(|x| *x == self.0) {
            l.swap_remove(i);
        }
    }
}
fn who(ip: String) -> Option<Who> {
    let mut l = WHO.lock().ok()?;
    if l.iter().filter(|x| **x == ip).count() >= 6 {
        return None;
    }
    l.push(ip.clone());
    Some(Who(ip))
}
fn reply(w: &mut impl Write, code: &str, ty: &str, b: &[u8]) -> Option<()> {
    let mut o = format!("HTTP/1.1 {code}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nContent-Security-Policy: {CSP}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n", b.len()).into_bytes();
    o.extend_from_slice(b);
    w.write_all(&o).ok()
}
/// 頼みの頭。同じ名前が 2 つあれば最初の物
pub struct Head {
    lines: Vec<String>,
}
impl Head {
    pub fn get(&self, k: &str) -> &str {
        self.lines[1..]
            .iter()
            .find_map(|l| {
                l.split_once(':')
                    .filter(|x| x.0.eq_ignore_ascii_case(k))
                    .map(|x| x.1.trim())
            })
            .unwrap_or("")
    }
}
/// 1 本の線。ok: 通してよい相手か（通すなら、数をかぞえるための番地）、file: ページ、to: 名前から行き先
pub fn serve<R: Clock, W: Write + Send + 'static>(
    raw: &TcpStream,
    mut r: R,
    mut w: W,
    ok: impl Fn(&Head) -> Option<String>,
    to: impl Fn(&str) -> Option<String>,
) -> Option<()> {
    r.end(Instant::now() + Duration::from_secs(6));
    let mut b = Vec::new();
    let n = loop {
        if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if b.len() > 16384 {
            return None;
        }
        let mut x = [0; 4096];
        let n = r.read(&mut x).ok()?;
        if n == 0 {
            return None;
        }
        b.extend_from_slice(&x[..n])
    };
    let rest = b.split_off(n);
    let h = Head {
        lines: String::from_utf8(b)
            .ok()?
            .trim_end()
            .split("\r\n")
            .map(|x| x.to_owned())
            .collect(),
    };
    if h.lines[0].is_empty() {
        return None;
    }
    let Some(ip) = ok(&h) else {
        return reply(&mut w, "403 Forbidden", "text/plain", b"");
    };
    let mut q = h.lines[0].split(' ');
    if q.next()? != "GET" {
        return reply(&mut w, "405 Method Not Allowed", "text/plain", b"");
    }
    let path = q.next()?.split('?').next()?;
    if let Some(n) = path.strip_prefix("/ws/") {
        let host = h.get("host");
        if !h.get("upgrade").eq_ignore_ascii_case("websocket")
            || h.get("origin") != format!("https://{host}")
        {
            return reply(&mut w, "403 Forbidden", "text/plain", b"");
        }
        let Some(_who) = who(ip) else {
            return reply(&mut w, "429 Too Many Requests", "text/plain", b"");
        };
        let Some(a) = to(n) else {
            return reply(&mut w, "404 Not Found", "text/plain", b"");
        };
        let Some(t) = a
            .parse()
            .ok()
            .and_then(|a| TcpStream::connect_timeout(&a, Duration::from_secs(5)).ok())
        else {
            return reply(&mut w, "502 Bad Gateway", "text/plain", b"");
        };
        w.write_all(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", b64(&sha1(format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", h.get("sec-websocket-key")).as_bytes()))).as_bytes()).ok()?;
        return pipe(raw, r, rest, w, t);
    }
    match page(path) {
        Some((f, ty)) => reply(&mut w, "200 OK", ty, body(f)),
        None => reply(&mut w, "404 Not Found", "text/plain", b""),
    }
}
const QUIET: Duration = Duration::from_secs(180);
fn pipe<R: Clock, W: Write + Send + 'static>(
    raw: &TcpStream,
    r: R,
    rest: Vec<u8>,
    mut w: W,
    mut t: TcpStream,
) -> Option<()> {
    let _ = raw.set_nodelay(true);
    let _ = t.set_nodelay(true);
    t.set_write_timeout(Some(Duration::from_secs(20))).ok()?;
    let mut t2 = t.try_clone().ok()?;
    let s2 = raw.try_clone().ok()?;
    let mut r = Ahead {
        a: Cursor::new(rest),
        r: BufReader::new(r),
    };
    let h = std::thread::spawn(move || {
        let mut b = vec![0; 65536];
        while let Ok(n @ 1..) = t2.read(&mut b[4..]) {
            let i = if n < 126 {
                b[2] = 0x82;
                b[3] = n as u8;
                2
            } else if n < 65536 {
                b[0] = 0x82;
                b[1] = 126;
                b[2] = (n >> 8) as u8;
                b[3] = n as u8;
                0
            } else {
                break;
            };
            if w.write_all(&b[i..4 + n]).is_err() {
                break;
            }
        }
        let _ = w.write_all(&[0x88, 0]);
        let _ = s2.shutdown(Shutdown::Both);
        let _ = t2.shutdown(Shutdown::Both);
    });
    let mut part = false;
    let mut go = || -> Option<()> {
        loop {
            r.r.get_mut().end(Instant::now() + QUIET);
            let mut h = [0; 2];
            r.read_exact(&mut h).ok()?;
            let op = h[0] & 15;
            if h[1] < 128 || h[0] & 0x70 != 0 || (op == 0) != part && op < 8 {
                return None;
            }
            if op < 8 {
                part = h[0] < 128
            }
            let mut n = (h[1] & 127) as usize;
            if n == 126 {
                let mut x = [0; 2];
                r.read_exact(&mut x).ok()?;
                n = u16::from_be_bytes(x) as usize
            } else if n == 127 {
                return None;
            }
            let mut k = [0; 4];
            r.read_exact(&mut k).ok()?;
            let mut d = vec![0; n];
            r.read_exact(&mut d).ok()?;
            for (i, x) in d.iter_mut().enumerate() {
                *x ^= k[i % 4]
            }
            match op {
                0 | 2 => t.write_all(&d).ok()?,
                9 | 10 => (),
                _ => return None,
            }
        }
    };
    go();
    let _ = raw.shutdown(Shutdown::Both);
    let _ = t.shutdown(Shutdown::Both);
    let _ = h.join();
    Some(())
}
/// 頭と一緒に先に届いていた分を、先に読む
struct Ahead<R> {
    a: Cursor<Vec<u8>>,
    r: BufReader<R>,
}
impl<R: Read> Read for Ahead<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self.a.read(b)? {
            0 => self.r.read(b),
            n => Ok(n),
        }
    }
}

/// 証明書と鍵。ファイルが新しくなれば（更新されれば）読み直す。読めない間は前の物を使う
pub struct Papers {
    cert: PathBuf,
    key: PathBuf,
    now: Mutex<(Option<SystemTime>, Arc<Cert>)>,
}
impl Papers {
    pub fn new(cert: PathBuf, key: PathBuf) -> Result<Papers, String> {
        let t = stamp(&cert, &key);
        let c = load(&cert, &key)?;
        Ok(Papers {
            cert,
            key,
            now: Mutex::new((t, Arc::new(c))),
        })
    }
    fn get(&self) -> Arc<Cert> {
        let mut g = self.now.lock().unwrap_or_else(|e| e.into_inner());
        let t = stamp(&self.cert, &self.key);
        if t.is_some() && t != g.0 {
            if let Ok(c) = load(&self.cert, &self.key) {
                *g = (t, Arc::new(c))
            }
        }
        g.1.clone()
    }
}
fn stamp(a: &PathBuf, b: &PathBuf) -> Option<SystemTime> {
    let m = |p| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    Some(m(a)?.max(m(b)?))
}
fn load(a: &PathBuf, b: &PathBuf) -> Result<Cert, String> {
    let r = |p: &PathBuf| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    Cert::load(&r(a)?, &r(b)?).map_err(|e| format!("{}: {e}", a.display()))
}
/// 自分で HTTPS を受ける。to は、/ws/ の後ろの名前から、暗号のまま渡す先（この機械の中）
pub fn https(
    l: TcpListener,
    p: Papers,
    to: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
) {
    let (p, to) = (Arc::new(p), Arc::new(to));
    for s in l.incoming() {
        let Ok(s) = s else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let Some(seat) = seat() else { continue };
        let (p, to) = (p.clone(), to.clone());
        std::thread::spawn(move || {
            let _seat = seat;
            one(s, &p, &*to)
        });
    }
}
fn one(
    s: TcpStream,
    p: &Papers,
    to: &(dyn Fn(&str) -> Option<String> + Send + Sync),
) -> Option<()> {
    let _ = s.set_nodelay(true);
    s.set_write_timeout(Some(Duration::from_secs(20))).ok()?;
    let ip = s.peer_addr().ok()?.ip().to_canonical().to_string();
    let r = Tls::accept(Until::new(&s, Duration::from_secs(8))?, &p.get(), &mut Os).ok()?;
    let w = r.twin(Until::new(&s, Duration::ZERO)?);
    let mut end = r.twin(Until::new(&s, Duration::ZERO)?);
    let x = serve(&s, r, w, |_| Some(ip.clone()), to);
    end.close();
    let _ = s.shutdown(Shutdown::Write);
    let _ = Until::new(&s, Duration::from_secs(2))
        .map(|mut u| while matches!(u.read(&mut [0; 4096]), Ok(1..)) {});
    x
}
