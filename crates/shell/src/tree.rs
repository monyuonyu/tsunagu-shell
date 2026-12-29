//! フォルダーの受け渡し（tsh cp -r）。中身を 1 本の流れにして送る。送る側も受ける側も、どちらの機械でも同じ物を使う
//!   頭: ファイルの数 u64・大きさの合計 u64（進み具合を出すためだけ。信じて使わない）
//!   1 件: 種類 1（1＝フォルダー、2＝ファイル、0＝おしまい）・権限 u32・日付 i64（1970 年からの秒）・場所の長さ u16・場所（「/」区切り。空なら頼んだ物そのもの）
//!   ファイルは続けて中身: 長さ u32 と中身のくり返し。0 で終わり、u32::MAX なら送る側が途中で読めなくなった（受ける側は捨てる）
//! 受ける側の決まり: 頼まれた場所の外には書かない。先に届いたフォルダーの中だけに置き、途中にリンクがあれば通らない。元に無い物を消すことはしない
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};
const PART: usize = 65536;
const BROKEN: u32 = u32::MAX;
fn bad(s: &str) -> io::Error {
    io::Error::other(s)
}
/// 写せなかった物。知らせるのは 50 件まで、数は全部かぞえる
pub struct Miss<'a> {
    pub n: usize,
    say: &'a mut dyn FnMut(String),
}
impl<'a> Miss<'a> {
    pub fn new(say: &'a mut dyn FnMut(String)) -> Self {
        Miss { n: 0, say }
    }
    fn add(&mut self, p: &str, why: &dyn std::fmt::Display) {
        self.n += 1;
        if self.n <= 50 {
            (self.say)(format!("{}: {why}\n", p.escape_debug()))
        }
    }
    pub fn end(&mut self) {
        if self.n > 50 {
            (self.say)(format!("ほか {} 件\n", self.n - 50))
        }
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sum {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
}

// ── 送る側
pub struct List {
    root: PathBuf,
    items: Vec<(String, bool)>,
    pub sum: Sum,
}
fn join(root: &Path, rel: &str) -> PathBuf {
    let mut p = root.to_owned();
    if !rel.is_empty() {
        p.extend(rel.split('/'))
    }
    p
}
/// 先に全部の名前を集める（写している先が元の中にあっても、終わらなくなることがない）。リンクと特別なファイルは写さずに知らせる
pub fn scan(root: &Path, miss: &mut Miss) -> io::Result<List> {
    let m = fs::metadata(root)?;
    let mut l = List {
        root: root.to_owned(),
        items: vec![(String::new(), m.is_dir())],
        sum: Sum::default(),
    };
    if m.is_file() {
        l.sum = Sum {
            files: 1,
            dirs: 0,
            bytes: m.len(),
        };
        return Ok(l);
    }
    if !m.is_dir() {
        return Err(bad("フォルダーでもファイルでもありません"));
    }
    l.sum.dirs = 1;
    let mut todo = vec![String::new()];
    while let Some(d) = todo.pop() {
        let es = match fs::read_dir(join(root, &d)).and_then(|r| r.collect::<io::Result<Vec<_>>>())
        {
            Ok(e) => e,
            Err(e) if d.is_empty() => return Err(e),
            Err(e) => {
                miss.add(&d, &e);
                continue;
            }
        };
        let mut es: Vec<_> = es.into_iter().map(|e| (e.file_name(), e)).collect();
        es.sort_by(|a, b| a.0.cmp(&b.0));
        for (n, e) in es {
            let rel = |n: &str| {
                if d.is_empty() {
                    n.to_owned()
                } else {
                    format!("{d}/{n}")
                }
            };
            let shown = rel(&n.to_string_lossy());
            let Some(r) = n.to_str().map(rel).filter(|r| r.len() <= u16::MAX as usize) else {
                miss.add(&shown, &"名前の文字が送れません");
                continue;
            };
            match e.metadata() {
                Err(x) => miss.add(&r, &x),
                Ok(m) if m.is_symlink() => miss.add(&r, &"リンクなので写しません"),
                Ok(m) if m.is_dir() => {
                    l.sum.dirs += 1;
                    l.items.push((r.clone(), true));
                    todo.push(r)
                }
                Ok(m) if m.is_file() => {
                    l.sum.files += 1;
                    l.sum.bytes += m.len();
                    l.items.push((r, false))
                }
                Ok(_) => miss.add(&r, &"ふつうのファイルではないので写しません"),
            }
        }
    }
    Ok(l)
}
fn mode(m: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.permissions().mode() & 0o777
    }
    #[cfg(windows)]
    {
        if m.is_dir() {
            0o755
        } else {
            0o644
        }
    }
}
fn head(w: &mut dyn Write, kind: u8, m: &fs::Metadata, rel: &str) -> io::Result<()> {
    let t = m
        .modified()
        .ok()
        .map_or(0, |t| match t.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        });
    w.write_all(
        &[
            &[kind][..],
            &mode(m).to_le_bytes(),
            &t.to_le_bytes(),
            &(rel.len() as u16).to_le_bytes(),
            rel.as_bytes(),
        ]
        .concat(),
    )
}
/// 返す誤りは、線が切れたときだけ。読めない物は知らせて先へ進む
pub fn send(
    l: &List,
    w: &mut dyn Write,
    miss: &mut Miss,
    step: &mut dyn FnMut(Sum),
) -> io::Result<Sum> {
    let mut s = Sum::default();
    w.write_all(&[l.sum.files.to_le_bytes(), l.sum.bytes.to_le_bytes()].concat())?;
    let mut b = vec![0; PART];
    for (rel, dir) in &l.items {
        let p = join(&l.root, rel);
        if *dir {
            match fs::metadata(&p) {
                Ok(m) => {
                    head(w, 1, &m, rel)?;
                    s.dirs += 1
                }
                Err(e) => miss.add(rel, &e),
            }
            continue;
        }
        let (mut f, m) = match fs::File::open(&p).and_then(|f| {
            let m = f.metadata()?;
            if m.is_file() {
                Ok((f, m))
            } else {
                Err(bad("ファイルではなくなりました"))
            }
        }) {
            Ok(x) => x,
            Err(e) => {
                miss.add(rel, &e);
                continue;
            }
        };
        head(w, 2, &m, rel)?;
        loop {
            match f.read(&mut b) {
                Ok(n) => {
                    w.write_all(&(n as u32).to_le_bytes())?;
                    if n == 0 {
                        s.files += 1;
                        break;
                    }
                    w.write_all(&b[..n])?;
                    s.bytes += n as u64;
                    step(s)
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
                Err(e) => {
                    w.write_all(&BROKEN.to_le_bytes())?;
                    miss.add(rel, &e);
                    break;
                }
            }
        }
    }
    w.write_all(&[0])?;
    w.flush()?;
    Ok(s)
}

// ── 受ける側
/// 場所の 1 段として使ってよい名前か。Windows は、別の物を指す名前（NUL・C:・後ろの点など）も断る
pub fn fine(n: &str, win: bool) -> bool {
    if n.is_empty() || n == "." || n == ".." || n.contains(['/', '\0']) {
        return false;
    }
    if !win {
        return true;
    }
    if n.ends_with(['.', ' ']) || n.contains(|c: char| c < ' ' || "\\:*?\"<>|".contains(c)) {
        return false;
    }
    let b = n.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let c: Vec<char> = b.chars().collect();
    !(matches!(&b[..], "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || c.len() == 4
            && matches!(&c[..3], ['C', 'O', 'M'] | ['L', 'P', 'T'])
            && matches!(c[3], '0'..='9' | '¹' | '²' | '³'))
}
/// 頼まれた先が今あるフォルダーなら、その中に元と同じ名前で。無ければ、その名前で作る
pub fn spot(to: PathBuf, leaf: &str) -> io::Result<PathBuf> {
    if !to.is_dir() {
        return Ok(to);
    }
    if !fine(leaf, cfg!(windows)) {
        return Err(bad("その名前では置けません"));
    }
    Ok(to.join(leaf))
}
fn num<const N: usize>(r: &mut dyn Read) -> io::Result<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b)?;
    Ok(b)
}
fn full(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}
/// 返す誤りは、続けられないとき（流れが切れた・壊れている・先を作れない・置き場がいっぱい）だけ
pub fn land(
    r: &mut dyn Read,
    root: &Path,
    miss: &mut Miss,
    step: &mut dyn FnMut(Sum, Sum),
) -> io::Result<Sum> {
    let all = Sum {
        files: u64::from_le_bytes(num(r)?),
        dirs: 0,
        bytes: u64::from_le_bytes(num(r)?),
    };
    let (mut s, mut first) = (Sum::default(), true);
    let mut ok: HashSet<String> = HashSet::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut fresh: Vec<(PathBuf, u32)> = Vec::new();
    let mut b = vec![0; PART];
    loop {
        let [k] = num(r)?;
        if k == 0 {
            break;
        }
        if k > 2 {
            return Err(bad("届いた物の形が変です"));
        }
        let mode = u32::from_le_bytes(num(r)?) & 0o777;
        let time = i64::from_le_bytes(num(r)?);
        let mut rel = vec![0; u16::from_le_bytes(num(r)?) as usize];
        r.read_exact(&mut rel)?;
        let rel = String::from_utf8(rel).map_err(|_| bad("届いた名前が変です"))?;
        let top = std::mem::take(&mut first);
        if top != rel.is_empty() {
            return Err(bad("届いた物の順番が変です"));
        }
        let p = if top {
            Ok(root.to_owned())
        } else if !rel.split('/').all(|n| fine(n, cfg!(windows))) {
            Err(bad("この機械では使えない名前です"))
        } else if !ok.contains(rel.rsplit_once('/').map_or("", |x| x.0)) {
            Err(bad("入れるフォルダーがありません"))
        } else if cfg!(windows) && !seen.insert(rel.to_lowercase()) {
            Err(bad("大文字と小文字だけがちがう物が、もうあります"))
        } else {
            Ok(join(root, &rel))
        };
        if k == 1 {
            match p.and_then(|p| mkdir(&p, top).map(|new| (p, new))) {
                Ok((p, new)) => {
                    if new {
                        fresh.push((p, mode))
                    }
                    ok.insert(rel);
                    s.dirs += 1
                }
                Err(e) if top || full(&e) => return Err(e),
                Err(e) => miss.add(&rel, &e),
            }
            continue;
        }
        let mut t = Err(bad(""));
        let mut p = p.and_then(|p| {
            let q = p.with_file_name(temp(s.files));
            t = crate::half::new(&q).map(|f| (f, q));
            if t.is_ok() {
                Ok(p)
            } else {
                std::mem::replace(&mut t, Err(bad(""))).map(|_| p)
            }
        }); // 別の名前で書いてから入れ替える
        let got = loop {
            let n = match num(r) {
                Ok(n) => u32::from_le_bytes(n),
                Err(e) => break Err(e),
            };
            if n == 0 {
                break Ok(true);
            }
            if n == BROKEN {
                break Ok(false);
            }
            if n as usize > PART {
                break Err(bad("届いた物の形が変です"));
            }
            let d = &mut b[..n as usize];
            if let Err(e) = r.read_exact(d) {
                break Err(e);
            }
            if p.is_ok() {
                if let Ok((f, _)) = &mut t {
                    match f.write_all(d) {
                        Ok(()) => {
                            s.bytes += n as u64;
                            step(s, all)
                        }
                        Err(e) if full(&e) => break Err(e),
                        Err(e) => p = Err(e),
                    }
                }
            }
        };
        if let Ok((f, q)) = t {
            let when = if time >= 0 {
                UNIX_EPOCH.checked_add(Duration::from_secs(time as u64))
            } else {
                UNIX_EPOCH.checked_sub(Duration::from_secs(time.unsigned_abs()))
            };
            if let Some(w) = when {
                let _ = f.set_times(fs::FileTimes::new().set_modified(w));
            }
            drop(f);
            if matches!(got, Ok(true)) {
                p = p.and_then(|p| {
                    perm(&q, mode)?;
                    fs::rename(&q, &p)?;
                    crate::half::done(&q);
                    Ok(p)
                })
            }
            if p.is_err() || !matches!(got, Ok(true)) {
                crate::half::drop(&q)
            }
        }
        if got? {
            match p {
                Ok(_) => {
                    s.files += 1;
                    step(s, all)
                }
                Err(e) if full(&e) => return Err(e),
                Err(e) => miss.add(&rel, &e),
            }
        }
    } // 送る側が読めなかった物は、送る側が知らせる
    for (p, m) in fresh.iter().rev() {
        if let Err(e) = perm(p, *m) {
            miss.add(&p.to_string_lossy(), &e)
        }
    }
    Ok(s)
} // 書けないフォルダーもあるので、権限は最後に中から付ける
/// 作ったら true。今ある物はそのまま使う（中の物は消さない）
fn mkdir(p: &Path, top: bool) -> io::Result<bool> {
    match if top {
        fs::metadata(p)
    } else {
        fs::symlink_metadata(p)
    } {
        Ok(m) if m.is_dir() => Ok(false),
        Ok(_) => Err(bad("同じ名前の、フォルダーではない物があります")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(p).map(|_| true),
        Err(e) => Err(e),
    }
}
fn perm(p: &Path, m: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(m))
    }
    #[cfg(windows)]
    {
        let _ = (p, m);
        Ok(())
    }
}
/// 書いている途中の名前。元の名前に足すと、長い名前（日本語なら 80 字ほど）で作れなくなる
pub fn temp(n: u64) -> String {
    format!(
        ".tsh-{}-{:x}-{n:x}",
        std::process::id(),
        UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos())
    )
}

/// 1 通ずつ届く物を、続いた流れとして読む
pub struct Feed<F> {
    next: F,
    b: Vec<u8>,
    at: usize,
}
impl<F: FnMut() -> Option<Vec<u8>>> Feed<F> {
    pub fn new(next: F) -> Self {
        Feed {
            next,
            b: vec![],
            at: 0,
        }
    }
}
impl<F: FnMut() -> Option<Vec<u8>>> Read for Feed<F> {
    fn read(&mut self, o: &mut [u8]) -> io::Result<usize> {
        while self.at == self.b.len() {
            match (self.next)() {
                Some(d) => {
                    self.b = d;
                    self.at = 0
                }
                None => return Ok(0),
            }
        }
        let n = o.len().min(self.b.len() - self.at);
        o[..n].copy_from_slice(&self.b[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
/// 書いた物を 1 通ずつ送る
pub struct Post<F>(pub F);
impl<F: FnMut(&[u8]) -> bool> Write for Post<F> {
    fn write(&mut self, d: &[u8]) -> io::Result<usize> {
        let n = d.len().min(PART);
        if n == 0 || (self.0)(&d[..n]) {
            Ok(n)
        } else {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub fn size(n: u64) -> String {
    let mut x = n as f64;
    for u in ["B", "KB", "MB", "GB"] {
        if x < 1000.0 {
            return if u == "B" {
                format!("{n} B")
            } else {
                format!("{x:.1} {u}")
            };
        }
        x /= 1000.0
    }
    format!("{x:.1} TB")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir() -> PathBuf {
        let p = std::env::temp_dir().join(temp(0));
        fs::create_dir(&p).unwrap();
        p
    }
    fn rec(k: u8, rel: &str, d: Option<&[u8]>) -> Vec<u8> {
        let mut v = [
            &[k][..],
            &0o644u32.to_le_bytes(),
            &0i64.to_le_bytes(),
            &(rel.len() as u16).to_le_bytes(),
            rel.as_bytes(),
        ]
        .concat();
        if k == 1 {
            v[1..5].copy_from_slice(&0o755u32.to_le_bytes())
        }
        if let Some(d) = d {
            if !d.is_empty() {
                v.extend((d.len() as u32).to_le_bytes());
                v.extend(d)
            }
            v.extend([0; 4])
        }
        v
    }
    fn put(to: &Path, r: &[Vec<u8>]) -> (io::Result<Sum>, usize) {
        let v = [&[0; 16][..], &r.concat(), &[0]].concat();
        let mut say = |_| ();
        let mut m = Miss::new(&mut say);
        let x = land(&mut &v[..], to, &mut m, &mut |_, _| ());
        (x, m.n)
    }
    #[test]
    fn names() {
        for n in [
            "a",
            "日本 語",
            ".git",
            "a..b",
            "COM",
            "com10",
            "console",
            "nul_",
        ] {
            assert!(fine(n, true) && fine(n, false), "{n}")
        }
        for n in ["", ".", "..", "a/b", "a\0"] {
            assert!(!fine(n, true) && !fine(n, false), "{n}")
        }
        for n in [
            "a\\b", "C:", "a:b", "NUL", "nul.txt", "Com1", "lpt9.x", "aux .c", "COM¹", "a.", "a ",
            "a\n", "a?",
        ] {
            assert!(!fine(n, true) && fine(n, false), "{n}")
        }
    }
    #[test]
    fn outside() {
        let d = dir();
        let t = d.join("t");
        fs::write(d.join("x"), "元").unwrap();
        let f = |r: &str| rec(2, r, Some(b"bad"));
        for r in ["../x", "a/../../x", "/tmp/x", "a//b", "./x", "nai/x", "a/"] {
            let (x, n) = put(&t, &[rec(1, "", None), rec(1, "a", None), f(r), f("ok")]);
            assert!(x.unwrap().files == 1 && n == 1, "{r}")
        }
        for r in ["..", "../y", "/tmp/y"] {
            let (x, n) = put(&t, &[rec(1, "", None), rec(1, r, None)]);
            assert!(x.unwrap().dirs == 1 && n == 1, "{r}")
        }
        assert!(
            put(&t, &[f("x")]).0.is_err()
                && put(&t, &[rec(1, "", None), rec(1, "", None)]).0.is_err()
        );
        assert_eq!(fs::read_to_string(d.join("x")).unwrap(), "元");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
        #[cfg(unix)]
        {
            fs::create_dir(d.join("soto")).unwrap();
            std::os::unix::fs::symlink(d.join("soto"), t.join("ln")).unwrap();
            let (x, n) = put(&t, &[rec(1, "", None), rec(1, "ln", None), f("ln/z")]);
            assert!(x.unwrap().files == 0 && n == 2);
            std::os::unix::fs::symlink(d.join("x"), t.join("lf")).unwrap();
            assert!(put(&t, &[rec(1, "", None), f("lf")]).0.unwrap().files == 1);
            assert_eq!(fs::read_to_string(d.join("x")).unwrap(), "元");
            assert_eq!(fs::read_dir(d.join("soto")).unwrap().count(), 0)
        }
        fs::remove_dir_all(d).unwrap()
    }
    #[test]
    fn cut() {
        let d = dir();
        let t = d.join("t");
        let v = [
            &[0; 16][..],
            &rec(1, "", None),
            &rec(2, "a", Some(&[7; 5000])),
            &rec(2, "b", Some(b"bb")),
            &[0],
        ]
        .concat();
        for n in 0..v.len() {
            let mut say = |_| ();
            let r = land(&mut &v[..n], &t, &mut Miss::new(&mut say), &mut |_, _| ());
            assert_eq!(r.unwrap_err().kind(), io::ErrorKind::UnexpectedEof, "{n}");
            if t.is_dir() {
                for e in fs::read_dir(&t).unwrap() {
                    let e = e.unwrap();
                    assert!(
                        e.file_name() == "a" && e.metadata().unwrap().len() == 5000
                            || e.file_name() == "b" && e.metadata().unwrap().len() == 2,
                        "{n} {e:?}"
                    )
                }
            }
        }
        let mut b = rec(2, "c", None);
        b.extend(3u32.to_le_bytes());
        b.extend(b"abc");
        b.extend(BROKEN.to_le_bytes());
        assert!(
            put(&t, &[rec(1, "", None), b, rec(2, "d", Some(b""))])
                .0
                .unwrap()
                .files
                == 1
        );
        assert!(!t.join("c").exists() && t.join("d").exists());
        assert_eq!(fs::read_dir(&t).unwrap().count(), 3);
        fs::remove_dir_all(d).unwrap()
    }
}
