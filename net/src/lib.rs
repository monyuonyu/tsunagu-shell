//! 普通の TCP で芯を使うための外側（OS の乱数・時刻・待ち時間の制限）と、画面を送るときの 1 通の形
use std::{io::{Read, Write}, net::TcpStream, time::{Duration, Instant, SystemTime, UNIX_EPOCH}}; use tsunagu_core::proto::*; pub use tsunagu_core::{self as core, proto::{Id, Peer, Seen}}; pub mod jpeg; pub mod book;
pub struct Os;
impl Rng for Os {
    #[cfg(unix)] fn fill(&mut self, b: &mut [u8]) -> Option<()> { std::fs::File::open("/dev/urandom").ok()?.read_exact(b).ok() }
    #[cfg(windows)] fn fill(&mut self, b: &mut [u8]) -> Option<()> { #[link(name = "bcrypt")] extern "system" { fn BCryptGenRandom(h: *mut u8, b: *mut u8, n: u32, f: u32) -> i32; } (unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), b.len() as u32, 2) } == 0).then_some(()) }
}
pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
fn take<const N: usize>(s: &mut impl Read) -> Option<Box<[u8; N]>> { let mut b: Box<[u8; N]> = vec![0; N].into_boxed_slice().try_into().ok()?; s.read_exact(&mut b[..]).ok()?; Some(b) }
/// 決めた時刻までしか待たない読み手。1 バイトずつ送って居座る相手も、時刻が来れば切れる
pub struct Until { pub s: TcpStream, pub end: Instant }
impl Until { pub fn new(s: &TcpStream, t: Duration) -> Option<Until> { Some(Until { s: s.try_clone().ok()?, end: Instant::now() + t }) } }
impl Read for Until { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { let t = self.end.saturating_duration_since(Instant::now()); if t.is_zero() { return Err(std::io::ErrorKind::TimedOut.into()) } self.s.set_read_timeout(Some(t))?; self.s.read(b) } }
impl Write for Until { fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.s.write(b) } fn flush(&mut self) -> std::io::Result<()> { Ok(()) } }
/// 受ける側。だめなら理由を言わずに None（呼ぶ側はただ閉じる）。最初の 1 通は 4 秒、全部で 12 秒まで。known は、合言葉を知っている相手と分かったときに 1 度呼ぶ
pub fn accept(s: &mut TcpStream, me: &Id, peers: &[Peer], seen: &std::sync::Mutex<Seen>, known: impl FnOnce()) -> Option<(Session, usize, [u8; 32])> {
    s.set_write_timeout(Some(Duration::from_secs(10))).ok()?; s.set_nodelay(true).ok()?; let mut u = Until::new(s, Duration::from_secs(4))?; let m = take::<M1>(&mut u)?;
    let (h, out) = Server::knock(me, peers, &mut *seen.lock().ok()?, &m[..], now(), &mut Os)?; known(); let who = h.who; s.write_all(&out).ok()?; u.end = Instant::now() + Duration::from_secs(8); let d = take::<M3>(&mut u)?; let (se, ok, fp) = h.finish(&d[..]).ok()?; s.write_all(&ok).ok()?; Some((se, who, fp))
}
pub fn connect(s: &mut TcpStream, me: &Id, server: &Peer) -> Option<Session> { s.set_nodelay(true).ok()?; let mut u = Until::new(s, Duration::from_secs(12))?; let (c, m) = Client::start(server, now(), &mut Os)?; s.write_all(&m).ok()?; let (w, d) = c.reply(me, &take::<REPLY>(&mut u)?[..], &mut Os).ok()?; s.write_all(&d).ok()?; let r = w.done(&take::<OK>(&mut u)?[..]).ok(); s.set_read_timeout(None).ok()?; r }
pub fn read(s: &mut TcpStream, se: &mut Rx, max: usize) -> Option<Vec<u8>> { let h = take::<4>(s)?; let mut d = vec![0; Session::need(*h, max).ok()?]; s.read_exact(&mut d).ok()?; se.open(&mut d).ok()?; Some(d) }
pub fn write(s: &mut TcpStream, se: &mut Tx, m: &[u8]) -> Option<()> { s.write_all(&se.seal(m).ok()?).ok() }

/// 携帯 → 機械
#[derive(Debug, PartialEq)] pub enum In { Ack(u32), Move(u16, u16), Button(u8, bool), Wheel(i16, i16), Key(u16, bool), Text(String), Quality(u8), /// 相手のクリップボードに入れる
    Clip(String), /// 相手のクリップボードをもらう（true なら、これから変わるのを少し待つ）
    Want(bool), /// ファイルを送る: 大きさと名前、中身、全部終わり
    Begin(u64, String), Data(Vec<u8>), End, /// 一覧の何番目を、どこから
    Fetch(u16, u64) }
/// クリップボードで渡せる大きさ（文字だけ）
pub const CLIP: usize = 256 << 10;
pub fn parse(d: &[u8]) -> Option<In> { let u = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]); Some(match (d.first()?, d.len()) { (0x10, 5) => In::Ack(u32::from_le_bytes(d[1..5].try_into().ok()?)), (0x11, 5) => In::Move(u(1), u(3)), (0x12, 3) if d[1] < 3 => In::Button(d[1], d[2] != 0), (0x13, 5) => In::Wheel(u(1) as i16, u(3) as i16), (0x14, 4) => In::Key(u(1), d[3] != 0), (0x15, 2..=4001) => In::Text(std::str::from_utf8(&d[1..]).ok()?.to_owned()), (0x16, 2) => In::Quality(d[1].clamp(20, 95)), (0x17, 2..) if d.len() <= CLIP + 1 => In::Clip(std::str::from_utf8(&d[1..]).ok()?.to_owned()), (0x18, 1) => In::Want(false), (0x18, 2) => In::Want(true), (0x19, 10..=520) => In::Begin(u64::from_le_bytes(d[1..9].try_into().ok()?), std::str::from_utf8(&d[9..]).ok()?.to_owned()), (0x1a, 2..=200_001) => In::Data(d[1..].to_vec()), (0x1b, 1) => In::End, (0x1c, 11) => In::Fetch(u(1), u64::from_le_bytes(d[3..11].try_into().ok()?)), _ => return None }) }
pub struct Tile { pub x: u16, pub y: u16, pub w: u16, pub h: u16, pub jpg: Vec<u8> }
pub fn hello(w: u16, h: u16, name: &str) -> Vec<u8> { [&[1u8][..], &w.to_le_bytes(), &h.to_le_bytes(), name.as_bytes()].concat() }
pub fn frame(seq: u32, t: &[Tile]) -> Vec<u8> { let mut o = vec![2]; o.extend_from_slice(&seq.to_le_bytes()); for t in t { for v in [t.x, t.y, t.w, t.h] { o.extend_from_slice(&v.to_le_bytes()) } o.extend_from_slice(&(t.jpg.len() as u32).to_le_bytes()); o.extend_from_slice(&t.jpg) } o }

/// 変わった所だけを、つながった四角にまとめて JPEG にする
pub struct Differ { w: usize, h: usize, old: Vec<u8> } pub const S: usize = 64;
impl Differ {
    pub fn new(w: usize, h: usize) -> Self { Differ { w, h, old: Vec::new() } } pub fn reset(&mut self) { self.old.clear() }
    /// px は上から順の BGRX。返すのは変わった四角（横につながる分は 1 つに）
    pub fn step(&mut self, px: &[u8], q: u8) -> Vec<Tile> {
        let (w, h) = (self.w, self.h); assert_eq!(px.len(), w * h * 4); let all = self.old.len() != px.len(); if all { self.old = vec![0; px.len()] } let mut r = Vec::new();
        for y in (0..h).step_by(S) { let hh = S.min(h - y); let mut x = 0; while x < w { let ww = S.min(w - x); let ch = |x: usize, ww: usize| all || (y..y + hh).any(|l| { let i = (l * w + x) * 4; px[i..i + ww * 4] != self.old[i..i + ww * 4] });
            if !ch(x, ww) { x += ww; continue } let x0 = x; x += ww; while x < w && ch(x, S.min(w - x)) { x += S.min(w - x) } r.push((x0, y, x - x0, hh)) } }
        for &(x, y, ww, hh) in &r { for l in y..y + hh { let i = (l * w + x) * 4; self.old[i..i + ww * 4].copy_from_slice(&px[i..i + ww * 4]) } }
        let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8); let c = r.len().div_ceil(n).max(1); std::thread::scope(|s| { let hs: Vec<_> = r.chunks(c).map(|c| s.spawn(move || c.iter().map(|&(x, y, ww, hh)| Tile { x: x as u16, y: y as u16, w: ww as u16, h: hh as u16, jpg: jpeg::encode(px, w * 4, x, y, ww, hh, q) }).collect::<Vec<_>>())).collect(); hs.into_iter().flat_map(|h| h.join().unwrap()).collect() })
    }
}
#[cfg(test)] mod tests { use super::*;
    #[test] fn tcp_and_silence() {
        let mut o = Os; let (s, c) = (Id::load(&o.get().unwrap()), Id::load(&o.get().unwrap())); let psk = o.get().unwrap(); let (ps, pc) = (Peer { fp: s.fp(), psk }, Peer { fp: c.fp(), psk }); let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let a = l.local_addr().unwrap();
        let t = std::thread::spawn(move || { let seen = Default::default(); let mut k = l.accept().unwrap().0; let mut se = accept(&mut k, &s, std::slice::from_ref(&pc), &seen, || ()).unwrap().0; let m = read(&mut k, &mut se.rx, MAX).unwrap(); write(&mut k, &mut se.tx, &m).unwrap(); let mut k = l.accept().unwrap().0; assert!(accept(&mut k, &s, &[pc], &seen, || ()).is_none()) });
        let mut k = TcpStream::connect(a).unwrap(); let mut se = connect(&mut k, &c, &ps).unwrap(); let m = vec![5; 300_000]; write(&mut k, &mut se.tx, &m).unwrap(); assert_eq!(read(&mut k, &mut se.rx, MAX).unwrap(), m); let mut k = TcpStream::connect(a).unwrap(); k.write_all(&[7; M1]).unwrap(); let mut v = Vec::new(); let _ = k.read_to_end(&mut v); assert!(v.is_empty()); t.join().unwrap()
    }
    #[test] fn bad_input_is_dropped() { for d in [&[][..], &[0x11], &[0x11, 0, 0, 0], &[0x12, 3, 1], &[0x15], &[0x15, 0xff], &[0x99, 1], &[0x17], &[0x17, 0xff], &[0x18, 1, 1], &[0x19; 9], &[0x1a], &[0x1c; 10], &vec![0x17; CLIP + 2]] { assert_eq!(parse(d), None) } assert_eq!(parse("\u{17}あ\nい".as_bytes()), Some(In::Clip("あ\nい".into()))); assert_eq!(parse(&[0x18]), Some(In::Want(false))); assert_eq!(parse("\u{15}日本".as_bytes()), Some(In::Text("日本".into()))) }
    #[test] fn differ() { let (w, h) = (200, 130); let mut d = Differ::new(w, h); let mut p = vec![30; w * h * 4]; assert_eq!(d.step(&p, 80).iter().map(|t| t.w as usize * t.h as usize).sum::<usize>(), w * h); assert!(d.step(&p, 80).is_empty()); p[(129 * w + 199) * 4] = 9; let t = d.step(&p, 80); assert_eq!((t.len(), t[0].x, t[0].y, t[0].w, t[0].h), (1, 192, 128, 8, 2)) }
}
