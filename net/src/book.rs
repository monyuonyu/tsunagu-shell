//! 登録した相手の一覧と、この機械の鍵の置き場
use crate::{core::proto::Rng, now, Id, Os, Peer}; use std::{fs, io::Write, path::Path, time::Duration};
pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() } pub fn unhex(s: &str) -> Option<[u8; 32]> { if s.len() != 64 || !s.is_ascii() { return None } let mut o = [0; 32]; for i in 0..32 { o[i] = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()? } Some(o) }
pub fn b64(d: &[u8]) -> String { const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"; let mut o = String::new(); for c in d.chunks(3) { let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; for i in 0..=c.len() { o.push(A[(v >> (18 - 6 * i) & 63) as usize] as char) } } o }
pub fn save(p: &Path, d: &[u8]) -> std::io::Result<()> { let t = p.with_extension("tmp"); { let mut o = fs::OpenOptions::new(); o.write(true).create(true).truncate(true); #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); } let mut f = o.open(&t)?; f.write_all(d)?; f.sync_all()? } let mut n = 0; loop { match fs::rename(&t, p) { #[cfg(unix)] Ok(()) => { if let Some(d) = p.parent() { let _ = fs::File::open(d).and_then(|d| d.sync_all()); } return Ok(()) }      // 入れ替えたこと自体も、電源が落ちても残るように
        Err(_) if n < 20 => { n += 1; std::thread::sleep(Duration::from_millis(50)) } r => return r } } }
/// 無ければ None。読めないだけのときは待って読み直し、それでもだめなら誤り（「無い」と間違えて作り直さない）
pub fn slurp(p: &Path) -> std::io::Result<Option<Vec<u8>>> { let mut n = 0; loop { match fs::read(p) { Ok(v) => return Ok(Some(v)), Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), Err(e) if n >= 20 => return Err(e), _ => { n += 1; std::thread::sleep(Duration::from_millis(50)) } } } }
pub fn lock(dir: &Path) -> std::io::Result<fs::File> { let f = fs::OpenOptions::new().create(true).write(true).truncate(false).open(dir.join("lock"))?; f.lock()?; Ok(f) }
/// 登録した相手。1 行＝名前・指紋・合言葉・期限（登録待ちのときだけ）・許し方（fp:指紋＝画面で「はい」を押した、no:指紋＝「いいえ」を押した、auto＝確かめない〔管理用の --text だけ〕、ok:番号＝その番号の端末だけ先に許した）
#[derive(Clone)] pub struct Row { pub name: String, pub peer: Peer, pub until: u64, pub allow: String }
impl Row { pub fn waiting(&self) -> bool { self.peer.fp == [0; 32] } /// 先に許してある相手か
    pub fn allowed(&self, fp: &[u8; 32]) -> bool { self.allow == "auto" || self.allow.strip_prefix("fp:") == Some(&hex(fp)) || self.allow.strip_prefix("ok:") == Some(&digits(&number(fp))) } pub fn label(&self) -> String { format!("{}（{}）", self.name, number(&self.peer.fp)) } }
pub fn digits(s: &str) -> String { s.chars().filter(|c| c.is_ascii_digit()).collect() }
/// 登録待ちの全部に、この番号の端末を許す。許した数
pub fn approve(dir: &Path, n: &str) -> std::io::Result<usize> { let n = digits(n); if n.len() != 6 { return Err(std::io::Error::other("番号は 6 桁です")) } edit(dir, |r| r.iter_mut().filter(|r| r.waiting()).map(|r| r.allow = format!("ok:{n}")).count()) }
/// 携帯の画面にも同じ番号が出る
pub fn number(fp: &[u8; 32]) -> String { let n = u32::from_be_bytes(fp[..4].try_into().unwrap()) % 1_000_000; format!("{:03} {:03}", n / 1000, n % 1000) }
pub fn rows(dir: &Path) -> std::io::Result<Vec<Row>> { let bad = || std::io::Error::other("peers.txt が壊れている"); let d = slurp(&dir.join("peers.txt"))?.unwrap_or_default(); let mut r = Vec::new(); for l in std::str::from_utf8(&d).map_err(|_| bad())?.lines().filter(|l| !l.is_empty()) { let v: Vec<_> = l.split('\t').collect(); if v.len() < 4 { return Err(bad()) } r.push(Row { name: v[0].into(), peer: Peer { fp: unhex(v[1]).ok_or_else(bad)?, psk: unhex(v[2]).ok_or_else(bad)? }, until: v[3].parse().map_err(|_| bad())?, allow: v.get(4).unwrap_or(&"").to_string() }) } r.retain(|r: &Row| !r.waiting() || r.until > now()); Ok(r) }
pub fn load(dir: &Path) -> std::io::Result<Vec<Row>> { let _l = lock(dir)?; rows(dir) }
pub fn edit<T>(dir: &Path, f: impl FnOnce(&mut Vec<Row>) -> T) -> std::io::Result<T> { let _l = lock(dir)?; let mut r = rows(dir)?; let t = f(&mut r); save(&dir.join("peers.txt"), r.iter().map(|r| format!("{}\t{}\t{}\t{}{}\n", r.name, hex(&r.peer.fp), hex(&r.peer.psk), r.until, if r.allow.is_empty() { String::new() } else { format!("\t{}", r.allow) })).collect::<String>().as_bytes())?; Ok(t) }
pub fn identity(dir: &Path) -> std::io::Result<Id> { let _l = lock(dir)?; let f = dir.join("id.bin"); if let Some(v) = slurp(&f)? { return Ok(Id::load(&<[u8; 64]>::try_from(v).map_err(|_| std::io::Error::other("id.bin が壊れている"))?)) } let s: [u8; 64] = Os.get().ok_or_else(|| std::io::Error::other("乱数が取れない"))?; save(&f, &s)?; Ok(Id::load(&s)) }
pub fn log(dir: &Path, m: &str) { let p = dir.join("log.txt"); if fs::metadata(&p).is_ok_and(|m| m.len() > 1_000_000) { let _ = fs::rename(&p, dir.join("log.old.txt")); } if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open(p) { let _ = writeln!(f, "{} {m}", now()); } }
pub fn pending(dir: &Path, name: &str, allow: &str) -> std::io::Result<[u8; 32]> { let psk: [u8; 32] = Os.get().ok_or_else(|| std::io::Error::other("乱数が取れない"))?; let name: String = name.chars().filter(|c| !c.is_control()).take(30).collect(); edit(dir, |b| b.push(Row { name, peer: Peer { fp: [0; 32], psk }, until: now() + 600, allow: allow.into() }))?; Ok(psk) }
/// 画面で押した答えを、登録待ちの行に残す（端末の線が切れていても、次につないだときに効く）
pub fn decide(dir: &Path, psk: &[u8; 32], fp: &[u8; 32], yes: bool) -> bool { edit(dir, |b| b.iter_mut().find(|r| r.waiting() && r.peer.psk == *psk).map(|r| r.allow = format!("{}:{}", if yes { "fp" } else { "no" }, hex(fp))).is_some()).unwrap_or(false) }
/// 登録を決める。会話の秘密から作った新しい合言葉に替える
pub fn enrol(dir: &Path, row: &mut Row, fp: [u8; 32], fresh: [u8; 32]) -> bool { let old = row.peer.psk; row.peer = Peer { fp, psk: fresh }; row.until = 0; row.allow.clear(); let r = row.clone(); edit(dir, |b| b.iter_mut().find(|x| x.waiting() && x.peer.psk == old).map(|x| *x = r).is_some()).unwrap_or(false) }
pub fn unb64(s: &str) -> Option<Vec<u8>> { let (mut o, mut a, mut n) = (Vec::new(), 0u32, 0); for x in s.bytes() { let v = match x { b'A'..=b'Z' => x - 65, b'a'..=b'z' => x - 71, b'0'..=b'9' => x + 4, b'-' => 62, b'_' => 63, _ => return None }; a = a << 6 | v as u32; n += 6; if n >= 8 { n -= 8; o.push((a >> n) as u8); a &= (1 << n) - 1 } } Some(o) }
/// 渡してよい鍵の 1 行:  tsh1 <鍵> <名前>
pub fn key_line(id: &Id, who: &str) -> String { format!("tsh1 {} {who}", b64(&id.card())) }
pub fn unline(s: &str) -> std::io::Result<[u8; 64]> { let e = |m: &str| std::io::Error::other(m.to_owned()); let mut v = s.split_whitespace(); if v.next() != Some("tsh1") { return Err(e("「tsh1 」で始まる 1 行ではありません")) } unb64(v.next().unwrap_or("")).and_then(|d| d.try_into().ok()).ok_or_else(|| e("鍵が壊れています（途中で切れていないか見てください）")) }
pub fn host() -> String { std::env::var("COMPUTERNAME").ok().or_else(|| fs::read_to_string("/etc/hostname").ok()).unwrap_or_default().trim().to_owned() }
/// この鍵の相手を入れる。同じ鍵の行は 1 つだけ
pub fn allow(dir: &Path, name: &str, key: &str) -> std::io::Result<String> { let peer = identity(dir)?.with(&unline(key)?).ok_or_else(|| std::io::Error::other("その鍵は使えません"))?; let name: String = name.chars().filter(|c| !c.is_control()).take(30).collect(); let row = Row { name, peer, until: 0, allow: String::new() }; let l = row.label(); edit(dir, |b| { b.retain(|r| r.peer.fp != row.peer.fp); b.push(row) })?; Ok(l) }

// ── 命令の許し。名簿（peers.txt）は 1 つで、入れた端末にできるのは画面だけ。命令も打てる端末は、名簿の隣の別のフォルダー（<名簿>-cmd/commands.txt、1 行に指紋 1 つ）に書く
// 外と話す画面の受付は名簿を書けるが、こちらは書けない（install-win.sh の icacls）。受付が乗っ取られても、命令の許しは増えない。このファイルが無い機械は、前のまま（命令は serve/ の別の名簿）
use std::path::PathBuf; pub fn rights(dir: &Path) -> PathBuf { let mut n = dir.file_name().unwrap_or_default().to_owned(); n.push("-cmd"); dir.with_file_name(n) }
/// 命令も打てる端末の指紋。読めない・形が変なら誤り（許していないとみなす側に倒す）
pub fn commands(dir: &Path) -> std::io::Result<Vec<[u8; 32]>> { let d = slurp(&rights(dir).join("commands.txt"))?.ok_or_else(|| std::io::Error::other("命令の許しのファイルが無い"))?; std::str::from_utf8(&d).ok().and_then(|t| t.lines().filter(|l| !l.trim().is_empty()).map(|l| unhex(l.trim())).collect()).ok_or_else(|| std::io::Error::other("commands.txt が壊れている")) }
pub fn shared(dir: &Path) -> bool { rights(dir).join("commands.txt").exists() }
/// f で書き替える。無ければ作る
pub fn set_commands(dir: &Path, f: impl FnOnce(&mut Vec<[u8; 32]>)) -> std::io::Result<()> { let r = rights(dir); fs::create_dir_all(&r)?; let _l = lock(&r)?; let mut v = if shared(dir) { commands(dir)? } else { vec![] }; f(&mut v); v.sort(); v.dedup(); save(&r.join("commands.txt"), v.iter().map(|x| hex(x) + "\n").collect::<String>().as_bytes()) }
/// 名前か番号で選んだ端末に、命令を許す・やめる。当たった数
pub fn grant(dir: &Path, who: &str, on: bool) -> std::io::Result<usize> { let v: Vec<[u8; 32]> = load(dir)?.iter().filter(|r| !r.waiting() && (r.name == who || digits(&number(&r.peer.fp)) == digits(who))).map(|r| r.peer.fp).collect(); if !v.is_empty() { set_commands(dir, |c| if on { c.extend(&v) } else { c.retain(|x| !v.contains(x)) })? } Ok(v.len()) }
#[cfg(test)] mod tests { use super::*;
    #[test] fn commands_are_apart() { let t = std::env::temp_dir().join(format!("tsu-book-{}", std::process::id())); let d = t.join("host"); fs::create_dir_all(&d).unwrap(); let row = |n: &str, k: u8| Row { name: n.into(), peer: Peer { fp: [k; 32], psk: [k; 32] }, until: 0, allow: String::new() }; edit(&d, |r| { r.push(row("携帯", 1)); r.push(row("PC", 2)); r.push(Row { until: now() + 99, ..row("待ち", 0) }) }).unwrap();
        assert!(!shared(&d) && commands(&d).is_err()); assert_eq!(grant(&d, "いない", true).unwrap(), 0); assert!(!shared(&d)); assert_eq!(grant(&d, "待ち", true).unwrap(), 0); assert_eq!(grant(&d, "PC", true).unwrap(), 1); assert_eq!(commands(&d).unwrap(), [[2; 32]]); assert_eq!(rights(&d), t.join("host-cmd")); assert_eq!(grant(&d, &number(&[1; 32]), true).unwrap(), 1); assert_eq!(grant(&d, "PC", false).unwrap(), 1); assert_eq!(commands(&d).unwrap(), [[1; 32]]);
        fs::write(t.join("host-cmd/commands.txt"), "zz\n").unwrap(); assert!(commands(&d).is_err() && grant(&d, "PC", true).is_err()); fs::remove_dir_all(t).unwrap() } }
