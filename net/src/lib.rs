//! 普通の TCP で芯を使うための外側（OS の乱数・時刻・待ち時間の制限）と、画面を送るときの 1 通の形
use std::{io::{Read, Write}, net::TcpStream, time::{Duration, Instant, SystemTime, UNIX_EPOCH}}; use tsunagu_core::proto::*; pub use tsunagu_core::{self as core, proto::{Id, Peer, Seen}}; pub mod wave; pub mod jpeg; pub mod png; pub mod book;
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

/// 相手の言う名前を、この機械で使えるファイル名にする。長すぎる物は、終わりの種類（.pdf など）を残して縮める（Linux は 255 バイトまで。重なったときの「 (2)」の分も空けておく）
pub fn safe(n: &str) -> String { let n = n.rsplit(['/', '\\']).next().unwrap_or(""); let s: String = n.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect(); let s = s.trim_end_matches(['.', ' ']).trim_start_matches(' '); let (a, x) = match s.rfind('.') { Some(i) if i > 0 && s.len() - i <= 20 => s.split_at(i), _ => (s, "") }; let mut k = 0; for c in a.chars() { if k + c.len_utf8() + x.len() > 230 { break } k += c.len_utf8() } let s = format!("{}{x}", a[..k].trim_end_matches(' ')); let b = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if s.is_empty() { "file".into() } else if matches!(&b[..], "CON" | "PRN" | "AUX" | "NUL") || b.len() == 4 && (b.starts_with("COM") || b.starts_with("LPT")) && b.ends_with(|c: char| c.is_ascii_digit()) { format!("_{s}") } else { s } }
#[cfg(test)] mod names { #[test] fn long_ones() { let a = super::safe(&("あ".repeat(130) + ".pdf")); assert!(a.len() <= 234 && a.ends_with(".pdf") && a.starts_with("ああ"), "{a}"); assert_eq!(super::safe(&"い".repeat(300)).chars().count(), 76); assert_eq!([super::safe(".bashrc"), super::safe("a/con.txt"), super::safe("  .. ")], [".bashrc", "_con.txt", "file"]) } }
/// 時計のずれで断ったときの、記録に残す言葉
pub fn late(seen: &std::sync::Mutex<Seen>) -> Option<String> { let n = seen.lock().ok()?.skew.take()?; Some(format!("時計が {} 秒ずれている端末を断った（登録はある。どちらかの時計を合わせる）", n.unsigned_abs())) }
/// 来た線を順に渡す。番号札が足りないなどで受けられないときは、少し休む（休まないと空回りする）
pub fn callers(l: &std::net::TcpListener) -> impl Iterator<Item = TcpStream> + '_ { l.incoming().filter_map(|s| s.map_err(|_| std::thread::sleep(Duration::from_millis(50))).ok()) }

/// 携帯 → 機械
#[derive(Debug, PartialEq)] pub enum In { /// 見せる画面を選ぶ（0 から。ALL なら全部を並べて）
    Pick(u8), Ack(u32), Move(u16, u16), Button(u8, bool), Wheel(i16, i16), Key(u16, bool), Text(String), Quality(u8), /// 相手のクリップボードに入れる
    Clip(String), /// 相手のクリップボードをもらう（true なら、これから変わるのを少し待つ）
    Want(bool), /// Want(true) と同じだが、フォルダーは名前だけ（大きさ -1）。zip は作らない。知らない古い相手は Want(true) として答える
    Names, /// ファイルを送る: 大きさと名前、中身、全部終わり
    Begin(u64, String), Data(Vec<u8>), End, /// 送った 1 つは PNG の画像。ファイルではなく、画像としてクリップボードに入れる
    EndPic, /// 一覧の何番目を、どこから
    Fetch(u16, u64), /// 押している間の合図。途切れたら、押したままの物を全部離す
    Beat, Free, /// 端末にできること（下の CAN_…）
    Can(u8), /// 動画がつながらなくなった。前に頼らない絵から始めてほしい
    Key0, /// 絵が届いた（まだ描いていない）
    Got(u32), /// いまの場所から、これだけ動かす（ゲームの視点）
    Nudge(i16, i16) }
/// 矢印を自分で描ける・中身をずらせる
pub const CAN_CURSOR: u8 = 1; pub const CAN_SHIFT: u8 = 2; /// 小さく送った四角を、元の大きさに伸ばして描ける（回線に合わせて粗く送ってよい）
pub const CAN_ROUGH: u8 = 4; /// 動画（H.264・H.265。どちらも 1 枚ずつの Annex B）を開ける
pub const CAN_H264: u8 = 8; pub const CAN_HEVC: u8 = 16; /// 届いた合図（Got）を、描き終わった合図（Ack）とは別に、すぐ返す
pub const CAN_GOT: u8 = 32; /// 音を送ってほしい（12 ‖ AAC-LC の 1 枠。48000 回・左右 2 つ）
pub const CAN_SOUND: u8 = 64; /// 自作の縮め方の音も鳴らせる（13 ‖ wave.rs の 1 通）。CAN_SOUND が無ければ、こちらだけ
pub const CAN_WAVE: u8 = 128;
/// クリップボードで渡せる大きさ（文字だけ）
pub const CLIP: usize = 256 << 10;
pub fn parse(d: &[u8]) -> Option<In> { let u = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]); Some(match (d.first()?, d.len()) { (0x22, 2) => In::Pick(d[1]), (0x10, 5) => In::Ack(u32::from_le_bytes(d[1..5].try_into().ok()?)), (0x11, 5) => In::Move(u(1), u(3)), (0x12, 3) if d[1] < 3 => In::Button(d[1], d[2] != 0), (0x13, 5) => In::Wheel(u(1) as i16, u(3) as i16), (0x14, 4) => In::Key(u(1), d[3] != 0), (0x15, 2..=4001) => In::Text(std::str::from_utf8(&d[1..]).ok()?.to_owned()), (0x16, 2) => In::Quality(d[1].clamp(20, 95)), (0x17, 2..) if d.len() <= CLIP + 1 => In::Clip(std::str::from_utf8(&d[1..]).ok()?.to_owned()), (0x18, 1) => In::Want(false), (0x18, 2) if d[1] == 2 => In::Names, (0x18, 2) => In::Want(true), (0x19, 10..=2000) => In::Begin(u64::from_le_bytes(d[1..9].try_into().ok()?), std::str::from_utf8(&d[9..]).ok()?.to_owned()), (0x1a, 2..=200_001) => In::Data(d[1..].to_vec()), (0x1b, 1) => In::End, (0x1b, 2) => In::EndPic, (0x1d, 1) => In::Beat, (0x1d, 2) => In::Free, (0x1e, 2) => In::Can(d[1]), (0x1f, 1) => In::Key0, (0x21, 5) => In::Nudge(u(1) as i16, u(3) as i16), (0x20, 5) => In::Got(u32::from_le_bytes(d[1..5].try_into().ok()?)), (0x1c, 11) => In::Fetch(u(1), u64::from_le_bytes(d[3..11].try_into().ok()?)), _ => return None }) }
pub struct Tile { pub x: u16, pub y: u16, pub w: u16, pub h: u16, pub jpg: Vec<u8> }
pub fn hello(w: u16, h: u16, name: &str) -> Vec<u8> { [&[1u8][..], &w.to_le_bytes(), &h.to_le_bytes(), name.as_bytes()].concat() }
/// 画面 1 枚。場所は、並べたときの左上（主の画面が 0, 0 とは限らない。左や上にあれば負）
#[derive(Clone, Debug, PartialEq, Default)] pub struct Pane { pub x: i32, pub y: i32, pub w: u32, pub h: u32, pub main: bool } /// 全部の画面
pub const ALL: u8 = 255; /// まだ選んでいない（主の画面）
pub const MAIN: u8 = 254;
/// 画面の一覧: 14 ‖ いま見せている番号（ALL なら全部） ‖ 枚数 ‖ 1 枚ごとに 左 i16・上 i16・幅 u16・高さ u16・主か。知らない端末は読み飛ばす
pub fn panes(now: u8, v: &[Pane]) -> Vec<u8> { let v = &v[..v.len().min(16)]; let mut o = vec![14, now, v.len() as u8]; for p in v { o.extend((p.x.clamp(-32768, 32767) as i16).to_le_bytes()); o.extend((p.y.clamp(-32768, 32767) as i16).to_le_bytes()); o.extend((p.w.min(65535) as u16).to_le_bytes()); o.extend((p.h.min(65535) as u16).to_le_bytes()); o.push(p.main as u8) } o }
pub fn unpanes(d: &[u8]) -> Option<(u8, Vec<Pane>)> { if d.len() < 3 || d[0] != 14 || d.len() != 3 + d[2] as usize * 9 { return None } let i = |c: &[u8], k: usize| i16::from_le_bytes([c[k], c[k + 1]]) as i32; let u = |c: &[u8], k: usize| u16::from_le_bytes([c[k], c[k + 1]]) as u32; Some((d[1], d[3..].chunks_exact(9).map(|c| Pane { x: i(c, 0), y: i(c, 2), w: u(c, 4), h: u(c, 6), main: c[8] != 0 }).collect())) }
/// 全部を囲む四角（左・上・幅・高さ）
pub fn bounds(v: &[Pane]) -> (i32, i32, u32, u32) { let (l, t) = (v.iter().map(|p| p.x).min().unwrap_or(0), v.iter().map(|p| p.y).min().unwrap_or(0)); let (r, b) = (v.iter().map(|p| p.x + p.w as i32).max().unwrap_or(0), v.iter().map(|p| p.y + p.h as i32).max().unwrap_or(0)); (l, t, (r - l) as u32, (b - t) as u32) }
/// 選ばれた番号から、実際に見せる番号と場所。無くなった画面を選んでいたら主の画面、1 枚しか無ければ「全部」もその 1 枚
pub fn place(pick: u8, v: &[Pane]) -> (u8, (i32, i32, u32, u32)) { if pick == ALL && v.len() > 1 { return (ALL, bounds(v)) } let k = if (pick as usize) < v.len() { pick as usize } else { v.iter().position(|p| p.main).unwrap_or(0) }; (k as u8, v.get(k).map_or((0, 0, 0, 0), |p| (p.x, p.y, p.w, p.h))) }
#[cfg(test)] mod screens { use super::*; #[test] fn list() { let v = vec![Pane { x: 0, y: 0, w: 1920, h: 1080, main: true }, Pane { x: -1280, y: 56, w: 1280, h: 1024, main: false }, Pane { x: 1920, y: -400, w: 1080, h: 1920, main: false }]; assert_eq!(unpanes(&panes(1, &v)), Some((1, v.clone()))); assert_eq!(bounds(&v), (-1280, -400, 4280, 1920)); assert_eq!(place(MAIN, &v), (0, (0, 0, 1920, 1080))); assert_eq!(place(2, &v), (2, (1920, -400, 1080, 1920))); assert_eq!(place(7, &v).0, 0); assert_eq!(place(ALL, &v), (ALL, bounds(&v))); assert_eq!(place(ALL, &v[1..2]), (0, (-1280, 56, 1280, 1024))); assert_eq!(place(ALL, &[]), (0, (0, 0, 0, 0))); assert!(unpanes(&panes(1, &v)[..20]).is_none()); assert_eq!(parse(&[0x22, 255]), Some(In::Pick(ALL))) } }
pub fn frame(seq: u32, t: &[Tile]) -> Vec<u8> { let mut o = vec![2]; o.extend_from_slice(&seq.to_le_bytes()); for t in t { for v in [t.x, t.y, t.w, t.h] { o.extend_from_slice(&v.to_le_bytes()) } o.extend_from_slice(&(t.jpg.len() as u32).to_le_bytes()); o.extend_from_slice(&t.jpg) } o }

/// 絵の 1 通（端末が CAN_SHIFT を持つとき）: 10 ‖ 通し番号 4 ‖ ずらしの数 u8 ‖ ずらし（左・元の上・先の上・幅・高さ。u16 ずつ） ‖ あとは frame と同じ四角の列
pub fn frame2(seq: u32, m: &[Shift], t: &[Tile]) -> Vec<u8> { let mut o = vec![10]; o.extend_from_slice(&seq.to_le_bytes()); o.push(m.len() as u8); for m in m { for v in [m.x, m.from, m.to, m.w, m.h] { o.extend_from_slice(&v.to_le_bytes()) } } o.extend_from_slice(&frame(0, t)[5..]); o }
/// 動画の 1 枚: 11 ‖ 通し番号 4 ‖ 種類（0 = H.264、1 = H.265） ‖ 前に頼らない絵か ‖ 中身。端末は画面いっぱいに伸ばして描く
pub fn film(seq: u32, hevc: bool, key: bool, d: &[u8]) -> Vec<u8> { [&[11u8][..], &seq.to_le_bytes(), &[hevc as u8, key as u8], d].concat() }
/// 矢印の場所（見えないときは show = 0）と形（基準の点・幅・高さ・RGBA）
pub fn cursor(x: i32, y: i32, show: bool) -> Vec<u8> { [&[8u8][..], &(x.clamp(-999, 32000) as i16).to_le_bytes(), &(y.clamp(-999, 32000) as i16).to_le_bytes(), &[show as u8]].concat() }
pub struct Arrow { pub hx: u16, pub hy: u16, pub w: u16, pub h: u16, pub px: Vec<u8> } pub fn arrow(a: &Arrow) -> Vec<u8> { [&[9u8][..], &a.hx.to_le_bytes(), &a.hy.to_le_bytes(), &a.w.to_le_bytes(), &a.h.to_le_bytes(), &a.px].concat() }

/// 縦にずれただけの所
#[derive(Debug, Clone, Copy, PartialEq)] pub struct Shift { pub x: u16, pub from: u16, pub to: u16, pub w: u16, pub h: u16 }
fn line(b: &[u8]) -> u64 { let mut h = 0x9e37_79b9_7f4a_7c15u64; for c in b.chunks_exact(8) { h = (h ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(0xff51_afd7_ed55_8ccd).rotate_left(29) } for c in b.chunks_exact(8).remainder() { h = (h ^ *c as u64).wrapping_mul(0xff51_afd7_ed55_8ccd).rotate_left(29) } h }
/// 変わった所だけを、つながった四角にまとめて JPEG にする
/// 粗さの段（画質の割合・縮める倍率）。0 が仕上げ
const ROUGH: [(u32, usize); 5] = [(100, 1), (55, 1), (75, 2), (40, 2), (45, 4)];
/// rough はマスごとの、いまの粗さ。cost は段ごとの、1 ドットあたりの大きさの見込み（バイト）
pub struct Differ { w: usize, h: usize, old: Vec<u8>, rough: Vec<u8>, cost: [f32; 5], area: usize } pub const S: usize = 64; /// 1 回に送る四角の合計の上限。見込みより大きくなったら、粗くして描き直す（1 通の上限 proto::MAX を超えると、線が切れる）
const HUGE: usize = 4 << 20;
impl Differ {
    pub fn new(w: usize, h: usize) -> Self { Differ { w, h, old: Vec::new(), rough: vec![0; w.div_ceil(S) * h.div_ceil(S)], cost: [0.12, 0.07, 0.035, 0.022, 0.009], area: 0 } }
    /// スクロールを見つけ、覚えている絵の方もずらす。縦に 64 ドット幅の帯ごとに、1 行ずつの指紋を前の絵と比べ、同じ中身（次の行との組で見る。同じ行が続く絵でも、変わり目で見分けられる）がいちばん多く集まるずれを選ぶ
    pub fn shift(&mut self, px: &[u8]) -> Vec<Shift> {
        let (w, h) = (self.w, self.h); if self.old.len() != px.len() || h < 2 * S { return vec![] } let cols: Vec<usize> = (0..w).step_by(S).collect(); let ch: Vec<usize> = cols.iter().copied().filter(|&x| { let n = S.min(w - x) * 4; (0..h).step_by(5).filter(|y| { let i = (y * w + x) * 4; px[i..i + n] != self.old[i..i + n] }).count() * 5 > h / 6 }).collect(); if ch.len() < 3 { return vec![] }      // 少ししか変わっていなければ、探すより送る方が早い
        let sum = |b: &[u8], x: usize| -> Vec<u64> { let n = S.min(w - x) * 4; (0..h).map(|y| { let i = (y * w + x) * 4; line(&b[i..i + n]) }).collect() }; let (old, n) = (&self.old, std::thread::available_parallelism().map_or(4, |n| n.get()).min(8)); let hs: Vec<(usize, Vec<u64>, Vec<u64>)> = std::thread::scope(|s| { let t: Vec<_> = ch.chunks(ch.len().div_ceil(n)).map(|c| s.spawn(move || c.iter().map(|&x| (x, sum(old, x), sum(px, x))).collect::<Vec<_>>())).collect(); t.into_iter().flat_map(|t| t.join().unwrap()).collect() });
        let mut vote: std::collections::HashMap<i32, u32> = Default::default(); for (_, a, b) in &hs { let once = |v: &[u64]| { let mut m: std::collections::HashMap<u64, i32> = Default::default(); for (y, k) in v.windows(2).map(|k| k[0].rotate_left(17) ^ k[1].wrapping_mul(0x9e37_79b9_7f4a_7c15)).enumerate() { m.entry(k).and_modify(|e| *e = -1).or_insert(y as i32); } m }; let (a, b) = (once(a), once(b)); for (k, y) in &b { if *y >= 0 { if let Some(&z) = a.get(k) { if z >= 0 && z != *y { *vote.entry(y - z).or_default() += 1 } } } } }
        let Some((&d, &n)) = vote.iter().max_by_key(|(d, n)| (**n, -d.abs())) else { return vec![] }; if n < 40 { return vec![] } let mut r: Vec<Shift> = Vec::new();
        for (x, a, b) in &hs { let (mut best, mut at, mut some) = ((0, 0), None, 0); for y in 0..=h { let z = y as i32 - d; let same = y < h && z >= 0 && (z as usize) < h && b[y] == a[z as usize]; if same { at.get_or_insert(y); some += (b[y] != a[y]) as usize } else if let Some(t) = at.take() { if some > 16 && y - t > best.1 { best = (t, y - t) } some = 0 } }
            if best.1 >= 48 { let (to, k) = best; let s = Shift { x: *x as u16, from: (to as i32 - d) as u16, to: to as u16, w: S.min(w - x) as u16, h: k as u16 }; match r.last_mut() { Some(l) if l.x + l.w == s.x && (l.to, l.h) == (s.to, s.h) => l.w += s.w, _ => r.push(s) } } }
        let (cw, was) = (w.div_ceil(S), self.rough.clone()); for s in &r { for cx in s.x as usize / S..(s.x + s.w) as usize / S + ((s.x + s.w) as usize % S != 0) as usize { for cy in s.to as usize / S..=(s.to + s.h - 1) as usize / S { let (a, b) = ((cy * S).max(s.to as usize) as i32 - d, ((cy + 1) * S).min((s.to + s.h) as usize) as i32 - 1 - d); for c in [a, b] { let i = &mut self.rough[cy * cw + cx]; *i = (*i).max(was[c as usize / S * cw + cx]) } } } }      // 粗い所をずらしたら、行き先も粗い
        for s in &r { let (x, n, from, to, k) = (s.x as usize, s.w as usize * 4, s.from as usize, s.to as usize, s.h as usize); let mut go = |i: usize| { let a = ((from + i) * w + x) * 4; self.old.copy_within(a..a + n, ((to + i) * w + x) * 4) }; if to > from { (0..k).rev().for_each(&mut go) } else { (0..k).for_each(&mut go) } } r }
    /// px は上から順の BGRX。返すのは変わった四角（横につながる分は 1 つに）
    pub fn step(&mut self, px: &[u8], q: u8) -> Vec<Tile> { let r = self.find(px); let mut q = q; loop { let t = self.draw(px, &r, q, 0); if q <= 12 || t.iter().map(|t| t.jpg.len()).sum::<usize>() <= HUGE { return t } q = q / 2 + 6 } }
    /// 送ってよい量（バイト）に収まる粗さで送る。余りがあれば、前に粗く送った所を仕上げる。返す 2 つ目は、まだ粗い所が残っているか
    pub fn fit(&mut self, px: &[u8], q: u8, room: usize) -> (Vec<Tile>, bool) {
        let r = self.find(px); let area: usize = r.iter().map(|r| r.2 * r.3).sum(); let cw = self.w.div_ceil(S); let mut lv = (0..5).find(|&l| area as f32 * self.cost[l] <= room as f32).unwrap_or(4); let mut t = self.draw(px, &r, q, lv); let mut used: usize = t.iter().map(|t| t.jpg.len()).sum(); while used > HUGE && lv < 4 { lv += 1; t = self.draw(px, &r, q, lv); used = t.iter().map(|t| t.jpg.len()).sum() }
        let mut hot = vec![false; self.rough.len()]; for r in &r { for x in (r.0..r.0 + r.2).step_by(S) { let i = r.1 / S * cw + x / S; self.rough[i] = lv as u8; hot[i] = true } }
        while used < room.min(HUGE) { let left = ((room - used).min(room / 4 + 1) as f32 / self.cost[0]) as usize; let mut v: Vec<(usize, usize, usize, usize)> = Vec::new(); let mut sum = 0; let mut worst: Vec<usize> = (0..hot.len()).filter(|&i| self.rough[i] > 0 && !hot[i]).collect(); if worst.is_empty() { break } worst.sort_by_key(|&i| (std::cmp::Reverse(self.rough[i]), i)); let mut pick = vec![]; for i in worst { let (x, y) = (i % cw * S, i / cw * S); let a = S.min(self.w - x) * S.min(self.h - y); if sum + a > left && !(pick.is_empty() && (t.is_empty() || used + (a as f32 * self.cost[0]) as usize <= room)) { break } sum += a; pick.push(i) } if pick.is_empty() { break } pick.sort();
            for i in pick { self.rough[i] = 0; let (x, y) = (i % cw * S, i / cw * S); let (ww, hh) = (S.min(self.w - x), S.min(self.h - y)); match v.last_mut() { Some(l) if l.1 == y && l.0 + l.2 == x => l.2 += ww, _ => v.push((x, y, ww, hh)) } } let u = self.draw(px, &v, q, 0); used += u.iter().map(|t| t.jpg.len()).sum::<usize>(); t.extend(u) }
        let more = self.rough.iter().any(|r| *r > 0); (t, more) }
    /// 動画から戻るとき: いま出ているのは動画の粗い絵なので、全部を仕上げの対象にする
    pub fn settle(&mut self, px: &[u8]) { self.old = px.to_vec(); self.rough.fill(3) }
    pub fn unfinished(&self) -> bool { self.old.is_empty() || self.rough.iter().any(|r| *r > 0) }
    /// 直前の fit・step で変わった広さの割合
    pub fn moved(&self) -> f32 { self.area as f32 / (self.w * self.h).max(1) as f32 }
    fn find(&mut self, px: &[u8]) -> Vec<(usize, usize, usize, usize)> {
        let (w, h) = (self.w, self.h); assert_eq!(px.len(), w * h * 4); let all = self.old.len() != px.len(); if all { self.old = vec![0; px.len()] } let mut r = Vec::new();
        for y in (0..h).step_by(S) { let hh = S.min(h - y); let mut x = 0; while x < w { let ww = S.min(w - x); let ch = |x: usize, ww: usize| all || (y..y + hh).any(|l| { let i = (l * w + x) * 4; px[i..i + ww * 4] != self.old[i..i + ww * 4] });
            if !ch(x, ww) { x += ww; continue } let x0 = x; x += ww; while x < w && ch(x, S.min(w - x)) { x += S.min(w - x) } r.push((x0, y, x - x0, hh)) } }
        for &(x, y, ww, hh) in &r { for l in y..y + hh { let i = (l * w + x) * 4; self.old[i..i + ww * 4].copy_from_slice(&px[i..i + ww * 4]) } }
        self.area = r.iter().map(|r| r.2 * r.3).sum(); r }
    fn draw(&mut self, px: &[u8], r: &[(usize, usize, usize, usize)], q: u8, lv: usize) -> Vec<Tile> {
        if r.is_empty() { return vec![] } let w = self.w; let (k, z) = ROUGH[lv]; let q = ((q as u32 * k / 100) as u8).max(12); let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8); let c = r.len().div_ceil(n).max(1); let v: Vec<Tile> = std::thread::scope(|s| { let hs: Vec<_> = r.chunks(c).map(|c| s.spawn(move || c.iter().map(|&(x, y, ww, hh)| Tile { x: x as u16, y: y as u16, w: ww as u16, h: hh as u16, jpg: if z == 1 { jpeg::encode(px, w * 4, x, y, ww, hh, q) } else { let (b, sw, sh) = small(px, w, (x, y, ww, hh), z); jpeg::encode(&b, sw * 4, 0, 0, sw, sh, q) } }).collect::<Vec<_>>())).collect(); hs.into_iter().flat_map(|h| h.join().unwrap()).collect() }); let (a, b) = v.iter().fold((0, 0), |s, t| (s.0 + t.w as usize * t.h as usize, s.1 + t.jpg.len())); if a > 0 { self.cost[lv] += (b as f32 / a as f32 - self.cost[lv]) * (a as f32 / (8 * S * S) as f32).clamp(0.05, 0.6) } v
    }
}
/// 平均して 1/z に縮める
fn small(px: &[u8], w: usize, (x, y, ww, hh): (usize, usize, usize, usize), z: usize) -> (Vec<u8>, usize, usize) { let (sw, sh) = (ww.div_ceil(z), hh.div_ceil(z)); let mut o = vec![0; sw * sh * 4]; for j in 0..sh { for i in 0..sw { let mut s = [0u32; 3]; let mut n = 0; for b in j * z..((j + 1) * z).min(hh) { for a in i * z..((i + 1) * z).min(ww) { let p = ((y + b) * w + x + a) * 4; for c in 0..3 { s[c] += px[p + c] as u32 } n += 1 } } for c in 0..3 { o[(j * sw + i) * 4 + c] = (s[c] / n) as u8 } } } (o, sw, sh) }
/// 回線の速さと遅れを、送った物が描き終わるまでの時間から見積もる
pub struct Pace { sent: std::collections::VecDeque<(u32, usize, Instant)>, top: u32, shown: u32, came: std::collections::VecDeque<(u32, Instant)>, ease: f64, lag: f64, last: Option<Instant>, pub rate: f64, rtt: f64, fly: usize, easy: u32, jam: u32, used: std::collections::VecDeque<(Instant, usize)>, acc: Option<(usize, Instant)>, /// いちばん短い往復: いまの区切りと、1 つ前の区切り
    low: [f64; 2], turn: Option<Instant> }
impl Default for Pace { fn default() -> Self { Pace { sent: Default::default(), top: 0, shown: 0, came: Default::default(), ease: 1.0, lag: 0.0, last: None, rate: 500e3, rtt: 1.0, fly: 0, easy: 0, jam: 0, used: Default::default(), acc: None, low: [f64::MAX; 2], turn: None } } }
impl Pace { /// at は、送り始めた時刻
    pub fn sent(&mut self, seq: u32, n: usize, at: Instant) { self.fly += n; self.top = seq; self.sent.push_back((seq, n, at)) }
    /// 描き終わった番号
    pub fn shown(&mut self, seq: u32, at: Instant) { if seq == self.shown { return } self.shown = seq; let mut t = None; while self.came.front().is_some_and(|c| seq.wrapping_sub(c.0) as i32 >= 0) { t = self.came.pop_front() } if let Some((_, c)) = t { self.lag += (at.saturating_duration_since(c).as_secs_f64() - self.lag) * 0.1; if self.lag > 0.028 { self.ease = (self.ease * 0.975).max(0.1) } else if self.lag < 0.018 { self.ease = (self.ease * 1.004).min(1.0) } } }      // 届いてから描くまでが長い端末には、量を減らす
    /// 届いた番号と時刻
    pub fn done(&mut self, seq: u32, at: Instant) { self.came.push_back((seq, at)); if self.came.len() > 64 { self.came.pop_front(); } while let Some(&(s, n, t)) = self.sent.front() { if seq.wrapping_sub(s) as i32 >= 0 { self.sent.pop_front(); self.fly -= n; let took = at.saturating_duration_since(t).as_secs_f64(); self.floor(took.max(0.0005), at); self.feel(n, took, at); let alone = self.last.is_none_or(|l| l <= t); let one = if alone { self.acc = Some((0, at)); (n > 6000).then(|| n as f64 / (if self.last.is_none() { took } else { took - self.rtt * 0.9 }).max(0.0015)) } else { let a = self.acc.get_or_insert((0, self.last.unwrap_or(t))); a.0 += n; let d = at.saturating_duration_since(a.1).as_secs_f64(); if d >= 0.030 && a.0 > 6000 { let r = a.0 as f64 / d; *a = (0, at); Some(r) } else { None } };      // 続けて届いた分は 30 ミリ秒ぶんまとめて割る（まとめて届く線で、何倍にも見えないように）
            if let Some(r) = one { if r > self.rate { self.rate += (r - self.rate) * 0.5 } else if took > self.rtt + 0.2 { self.rate += (r - self.rate) * 0.35 } } self.rate = self.rate.clamp(8e3, 200e6); self.last = Some(at) } else { break } } }
    /// いちばん短い往復は、最近の 6〜12 秒で見る。古い値を覚え続けると、往復が延びた線を「混んでいる」と取り違えて、下げ続けてしまう（混んだときは量を減らすので、その間に本当の短さが測れる）
    fn floor(&mut self, took: f64, at: Instant) { let t = *self.turn.get_or_insert(at); if at.saturating_duration_since(t) > Duration::from_secs(6) { self.low = [f64::MAX, self.low[0]]; self.turn = Some(at) } self.low[0] = self.low[0].min(took); self.rtt = self.low[0].min(self.low[1]) }
    /// 小さい物ばかり送っていると、速さは直接には測れない。使っているのに遅れが増えなければ余裕があると見て少しずつ増やし、遅れが続けて増えたら減らす
    fn feel(&mut self, n: usize, took: f64, at: Instant) { self.used.push_back((at, n)); while self.used.front().is_some_and(|u| at.saturating_duration_since(u.0).as_secs_f64() > 0.5) { self.used.pop_front(); } let busy = self.used.iter().map(|u| u.1).sum::<usize>() as f64 * 2.0 > self.rate * 0.4; if took < self.rtt + 0.030 { self.jam = 0; self.easy += busy as u32; if self.easy >= 6 { self.easy = 0; self.rate *= 1.12 } } else if took > self.rtt + 0.090 { self.easy = 0; self.jam += 1; if self.jam >= 4 { self.jam = 0; self.rate *= 0.8 } } else { self.easy = 0 } }
    /// 次を送ってよいか（線の中に溜めない）
    pub fn free(&self) -> bool { let wait = self.top.wrapping_sub(self.shown) as usize; wait <= self.sent.len() + 1 && (self.sent.is_empty() || self.sent.len() < 8 && (self.fly as f64) < self.rate * (self.rtt.min(0.4) + 0.012)) }
    /// 1 枚で使ってよい量: 線で 80 ミリ秒ぶん
    pub fn room(&self) -> usize { (self.rate * self.ease * 0.08).clamp(4e3, 4e6) as usize } pub fn waiting(&self) -> Option<Duration> { self.sent.front().map(|s| s.2.elapsed()) } }
#[cfg(test)] mod tests { use super::*;
    #[test] fn tcp_and_silence() {
        let mut o = Os; let (s, c) = (Id::load(&o.get().unwrap()), Id::load(&o.get().unwrap())); let psk = o.get().unwrap(); let (ps, pc) = (Peer { fp: s.fp(), psk }, Peer { fp: c.fp(), psk }); let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let a = l.local_addr().unwrap();
        let t = std::thread::spawn(move || { let seen = Default::default(); let mut k = l.accept().unwrap().0; let mut se = accept(&mut k, &s, std::slice::from_ref(&pc), &seen, || ()).unwrap().0; let m = read(&mut k, &mut se.rx, MAX).unwrap(); write(&mut k, &mut se.tx, &m).unwrap(); let mut k = l.accept().unwrap().0; assert!(accept(&mut k, &s, &[pc], &seen, || ()).is_none()) });
        let mut k = TcpStream::connect(a).unwrap(); let mut se = connect(&mut k, &c, &ps).unwrap(); let m = vec![5; 300_000]; write(&mut k, &mut se.tx, &m).unwrap(); assert_eq!(read(&mut k, &mut se.rx, MAX).unwrap(), m); let mut k = TcpStream::connect(a).unwrap(); k.write_all(&[7; M1]).unwrap(); let mut v = Vec::new(); let _ = k.read_to_end(&mut v); assert!(v.is_empty()); t.join().unwrap()
    }
    #[test] fn bad_input_is_dropped() { for d in [&[][..], &[0x11], &[0x11, 0, 0, 0], &[0x12, 3, 1], &[0x15], &[0x15, 0xff], &[0x99, 1], &[0x17], &[0x17, 0xff], &[0x18, 1, 1], &[0x19; 9], &[0x1a], &[0x1c; 10], &vec![0x17; CLIP + 2]] { assert_eq!(parse(d), None) } assert_eq!(parse("\u{17}あ\nい".as_bytes()), Some(In::Clip("あ\nい".into()))); assert_eq!(parse(&[0x18]), Some(In::Want(false))); assert_eq!(parse("\u{15}日本".as_bytes()), Some(In::Text("日本".into()))) }
    /// ずらしたあとに四角を重ねると、必ず今の絵と同じになる（見つけ方を間違えても、絵は壊れない）
    #[test] fn shifting() { let (w, h) = (700, 500); let mut r = 1u64; let mut rnd = move || { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r }; let page: Vec<u8> = (0..w * 3000).flat_map(|i| { let y = i / w; if y % 20 < 12 && i % w > 100 { ((i as u64 * 2654435761) >> 13).to_le_bytes()[..4].to_vec() } else { vec![250; 4] } }).collect(); let view = |top: usize| { let mut p = page[top * w * 4..(top + h) * w * 4].to_vec(); for y in 0..60 { for x in 0..w * 4 { p[y * w * 4 + x] = 40 } } p };
        let mut d = Differ::new(w, h); let mut shown = view(500); d.step(&shown, 80); let mut top = 500i64; let mut hit = 0; for k in 0..60 { let m = (rnd() % 400) as i64 - 200; top = (top + m).clamp(0, 2400); let mut now = view(top as usize); if k % 3 == 0 { let i = (rnd() % (w * h) as u64) as usize * 4; now[i] ^= 77 } let s = d.shift(&now); for s in &s { let c = shown.clone(); for i in 0..s.h as usize { for x in s.x as usize * 4..(s.x + s.w) as usize * 4 { shown[(s.to as usize + i) * w * 4 + x] = c[(s.from as usize + i) * w * 4 + x] } } } assert_eq!(shown, d.old); let t = d.step(&now, 80); let area: usize = t.iter().map(|t| t.w as usize * t.h as usize).sum(); for t in &t { for y in t.y as usize..(t.y + t.h) as usize { let (a, b) = ((y * w + t.x as usize) * 4, (y * w + (t.x + t.w) as usize) * 4); shown[a..b].copy_from_slice(&now[a..b]) } } assert_eq!(shown, now); if m.abs() > 1 && !s.is_empty() && area < w * h * 3 / 4 { hit += 1 } } assert!(hit > 45, "{hit}") }
    /// 狭い回線では粗くなり、止まれば必ず全部が仕上がる
    #[test] fn fits() { let (w, h) = (640, 400); let mut r = 5u64; let mut noise = || (0..w * h).flat_map(|_| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r.to_le_bytes()[..4].to_vec() }).collect::<Vec<u8>>(); let mut d = Differ::new(w, h); let mut p = noise(); for _ in 0..6 { d.fit(&p, 75, 20_000); p = noise() } let (t, more) = d.fit(&p, 75, 20_000); let n: usize = t.iter().map(|t| t.jpg.len()).sum(); assert!(n < 30_000 && more, "{n}"); let mut k = 0; loop { let (t, more) = d.fit(&p, 75, 20_000); let n: usize = t.iter().map(|t| t.jpg.len()).sum(); assert!(n < 40_000 && !t.is_empty(), "{n}"); k += 1; if !more { break } assert!(k < 60) } assert!(d.fit(&p, 75, 20_000).0.is_empty() && k > 3);
        let t = Instant::now(); let at = |s: f64| t + Duration::from_secs_f64(s); let run = |line: f64, sec: f64| { let mut p = Pace::default(); let mut q: std::collections::VecDeque<(u32, f64)> = Default::default(); let (mut now, mut end, mut i) = (0.0f64, 0.0f64, 0u32); while now < sec { while let Some(&(k, e)) = q.front() { if e > now { break } p.done(k, at(e)); p.shown(k, at(e)); q.pop_front(); } if p.free() { i += 1; let n = (p.rate * 0.7 / 60.0) as usize; end = end.max(now) + n as f64 / line; p.fly += n; p.top = i; p.sent.push_back((i, n, at(now))); q.push_back((i, end + 0.04)) } now += 1.0 / 60.0 } p.rate };      // 線の太さ line（バイト/秒）をまねて、見積もりが近くに落ち着くか
        // 途中で往復の時間が変わる線（Wi-Fi から携帯へ移ったときなど）。10 秒で変わり、しばらくで元の速さに戻る。遅れも溜めない
        for l in [300e3, 2.5e6] { for (d0, d1) in [(0.008, 0.110), (0.008, 0.070), (0.040, 0.160), (0.150, 0.020)] { let mut p = Pace::default(); let mut q: std::collections::VecDeque<(u32, f64)> = Default::default(); let (mut now, mut end, mut i, mut last, mut sent, mut worst) = (0.0f64, 0.0f64, 0u32, 0.0f64, 0.0, 0.0f64); while now < 120.0 { while let Some(&(k, e)) = q.front() { if e > now { break } p.done(k, at(e)); p.shown(k, at(e)); q.pop_front(); } if p.free() { i += 1; let n = (p.rate * 0.7 / 60.0) as usize; end = end.max(now) + n as f64 / l; if now > 25.0 { sent += n as f64; worst = worst.max(end - now) } p.sent(i, n, at(now)); last = last.max(end + if now < 10.0 { d0 } else { d1 }); q.push_back((i, last)) } now += 1.0 / 60.0 } assert!((l * 0.5..l * 3.5).contains(&p.rate) && sent / 95.0 > l * 0.5 && worst < 0.25, "往復 {d0}→{d1} 線 {l}: 見積もり {:.0} 送れた {:.0} 遅れ {worst:.2}", p.rate, sent / 95.0); if std::env::var_os("TSU_SHOW").is_some() { println!("往復 {d0}→{d1} 線 {l}: 見積もり {:.1} 倍・送れた {:.2}・遅れ {worst:.2}", p.rate / l, sent / 95.0 / l) } } }
        // まとめて届く線（20 ミリ秒の刻み）でも、何倍にも見積もらず、遅れを溜めない
        for l in [600e3, 2.5e6] { let mut p = Pace::default(); let mut q: std::collections::VecDeque<(u32, f64)> = Default::default(); let (mut now, mut end, mut i, mut top, mut worst) = (0.0f64, 0.0f64, 0u32, 0.0f64, 0.0f64); while now < 20.0 { while let Some(&(k, e)) = q.front() { if e > now { break } p.done(k, at(e)); p.shown(k, at(e)); q.pop_front(); } if now > 3.0 { top = top.max(p.rate); worst = worst.max(end - now) } if p.free() { i += 1; let n = (p.rate * 0.7 / 60.0) as usize; end = end.max(now) + n as f64 / l; p.sent(i, n, at(now)); q.push_back((i, ((end + 0.02) / 0.02).ceil() * 0.02)) } now += 1.0 / 60.0 } assert!(top < l * 2.5 && worst < 0.2, "まとめて {l} {top} {worst}") }
        for l in [120e3, 600e3, 2.5e6] { let r = run(l, 20.0); assert!((l * 0.6..l * 2.2).contains(&r), "{l} {r}") } }
    #[test] fn differ() { let (w, h) = (200, 130); let mut d = Differ::new(w, h); let mut p = vec![30; w * h * 4]; assert_eq!(d.step(&p, 80).iter().map(|t| t.w as usize * t.h as usize).sum::<usize>(), w * h); assert!(d.step(&p, 80).is_empty()); p[(129 * w + 199) * 4] = 9; let t = d.step(&p, 80); assert_eq!((t.len(), t[0].x, t[0].y, t[0].w, t[0].h), (1, 192, 128, 8, 2)) }
}
