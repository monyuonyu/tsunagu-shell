//! クリップボードの受け渡し（文字とファイル）。線 1 本に 1 つの係が、頼まれた順に 1 つずつ片づける
//! 返事: 5 ‖ 種類 ‖ 中身　種類 0 できない・1 もらった文字・2 文字を入れた・3 サインインの画面なので打ち込んだ・4 ファイルを入れた・5 ファイルの一覧（フォルダーは zip にする。渡せない数 u16・名前 \t 大きさ \n …）・6 文字でもファイルでもない物・7 変わっていない・8 渡せるファイルが無い・9 ファイルを受け取れなかった（理由）・10 画像（PNG の大きさ u64。中身は 65535 番のファイルとして取りに来る）
//!       6 ‖ 番号 u16 ‖ 場所 u64 ‖ 中身（空なら終わり）　7 ‖ 番号 u16 読めない
use crate::os;
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    time::{Duration, SystemTime},
};
use tsunagu_net::{safe, In, CLIP};
#[allow(dead_code)]
pub enum Got {
    Text(String),
    Files(Vec<PathBuf>),
    Image(Vec<u8>),
    Other,
    Same,
    No,
}
const ALL: u64 = 4 << 30;
const PART: u64 = 1 << 20;
/// 受け取っている途中のファイル。全部そろってから、まとめてクリップボードに入れる
struct Up {
    dir: PathBuf,
    now: Option<File>,
    left: u64,
    all: u64,
    got: Vec<PathBuf>,
    bad: String,
    count: u32,
}
impl Up {
    pub(crate) fn new(root: Option<PathBuf>) -> Result<Up, String> {
        let e = |e: std::io::Error| format!("置き場を作れません（{e}）");
        let root = root.ok_or("サインインしている人の置き場が分かりません")?;
        fs::create_dir_all(&root).map_err(e)?;
        for e in fs::read_dir(&root).map_err(e)?.flatten() {
            if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
                SystemTime::now()
                    .duration_since(t)
                    .is_ok_and(|d| d > Duration::from_secs(86400))
            }) {
                let _ = fs::remove_dir_all(e.path());
            }
        } // 1 日たった物は消す
        for n in 0..100 {
            let dir = root.join(format!("{}-{n}", tsunagu_net::now()));
            if fs::create_dir(&dir).is_ok() {
                return Ok(Up {
                    dir,
                    now: None,
                    left: 0,
                    all: 0,
                    got: vec![],
                    bad: String::new(),
                    count: 0,
                });
            }
        }
        Err("置き場を作れません".into())
    }
    fn begin(&mut self, size: u64, name: &str) {
        self.all = self.all.saturating_add(size);
        self.count += 1;
        if self.left > 0 || self.all > ALL || self.got.len() >= 500 || self.count > 20_000 {
            self.bad = "多すぎるか、大きすぎます".into()
        }
        if !self.bad.is_empty() {
            return;
        } // 「フォルダー/中/ファイル」なら、その形で置く（1 段ずつ名前を安全な物にするので、外へは出ない）。クリップボードに入れるのは一番上の 1 つだけ
        let v: Vec<String> = name
            .split('/')
            .filter(|x| !matches!(*x, "" | "." | ".."))
            .map(safe)
            .collect();
        if v.len() > 1 && v.len() < 40 {
            let top = self.dir.join(&v[0]);
            let to = v.iter().fold(self.dir.clone(), |p, x| p.join(x));
            let r =
                fs::create_dir_all(to.parent().unwrap_or(&top)).and_then(|_| File::create_new(&to));
            match r {
                Ok(f) => {
                    self.now = Some(f);
                    self.left = size;
                    if !self.got.contains(&top) {
                        self.got.push(top)
                    }
                }
                Err(e) => self.bad = format!("置けません（{e}）"),
            }
            return;
        }
        let s = safe(name);
        let mut p = self.dir.join(&s);
        let mut n = 2;
        while p.exists() {
            let q = Path::new(&s);
            p = self.dir.join(format!(
                "{} ({n}){}",
                q.file_stem().unwrap_or_default().to_string_lossy(),
                q.extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default()
            ));
            n += 1
        }
        match File::create_new(&p) {
            Ok(f) => {
                self.now = Some(f);
                self.left = size;
                self.got.push(p)
            }
            Err(e) => self.bad = format!("置けません（{e}）"),
        }
    }
    fn data(&mut self, d: &[u8]) {
        if !self.bad.is_empty() {
            return;
        }
        if d.len() as u64 > self.left {
            self.bad = "大きさが合いません".into();
            return;
        }
        if let Some(Err(e)) = self.now.as_mut().map(|f| f.write_all(d)) {
            self.bad = format!("書けません（{e}）");
            return;
        }
        self.left -= d.len() as u64
    }
    fn end(mut self) -> Result<Vec<PathBuf>, String> {
        self.now = None;
        if self.bad.is_empty() && (self.left > 0 || self.got.is_empty()) {
            self.bad = "最後まで届きませんでした".into()
        }
        if self.bad.is_empty() {
            Ok(self.got)
        } else {
            let _ = fs::remove_dir_all(&self.dir);
            Err(self.bad)
        }
    }
}
/// 渡す物の控え。相手が中身を取りに来るまで覚えておく
#[derive(Default)]
struct Out {
    files: Vec<PathBuf>,
    open: Option<(u16, File)>,
    pic: Vec<u8>,
    /// 作った zip の置き場。次に頼まれたときと、線が切れたときに消す
    made: Vec<PathBuf>,
}
impl Out {
    fn sweep(&mut self) {
        let old = std::mem::take(&mut self.made);
        os::as_user(|| {
            for d in old {
                let _ = fs::remove_dir_all(d);
            }
        });
    }
    /// クリップボードにある物の返事。names なら、フォルダーは名前だけ（zip を作らない）
    fn offer(&mut self, g: Got, names: bool) -> Vec<u8> {
        match g {
            Got::Text(t) if t.len() <= CLIP => [&[5, 1][..], t.as_bytes()].concat(),
            Got::Text(_) | Got::No => vec![5, 0],
            Got::Other => vec![5, 6],
            Got::Same => vec![5, 7],
            Got::Image(p) => {
                self.pic = p;
                [&[5, 10][..], &(self.pic.len() as u64).to_le_bytes()].concat()
            }
            Got::Files(v) => {
                self.open = None;
                self.files.clear();
                self.sweep();
                // 置き場は、本人の権限になる前に調べる（SYSTEM で動くときは、なってからでは調べられない）
                let root = os::inbox();
                let (mut l, mut skip) = (String::new(), 0u16);
                os::as_user(|| {
                    for p in v {
                        skip = skip.saturating_add(self.list(p, names, &root, &mut l))
                    }
                });
                if self.files.is_empty() {
                    return vec![5, 8];
                }
                [&[5, 5][..], &skip.to_le_bytes(), l.as_bytes()].concat()
            }
        }
    }
    /// 1 つを一覧に足す。返すのは、渡せない物の数
    fn list(&mut self, p: PathBuf, names: bool, root: &Option<PathBuf>, l: &mut String) -> u16 {
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let Ok(m) = fs::metadata(&p) else { return 1 };
        if m.is_dir() && names {
            *l += &format!("{}\t-1\n", safe(&name));
            self.files.push(p);
            return 0;
        }
        if self.files.len() >= 500 {
            return 1;
        }
        if m.is_file() {
            let n: String = name
                .chars()
                .map(|c| if c.is_control() { '_' } else { c })
                .collect();
            *l += &format!("{n}\t{}\n", m.len());
            self.files.push(p);
            return 0;
        }
        if !m.is_dir() {
            return 1;
        }
        let n = safe(&name);
        let Ok(u) = Up::new(root.clone()) else {
            return 1;
        };
        let z = u.dir.join(format!("{n}.zip"));
        let Some(Ok(k)) = File::create_new(&z).ok().map(|f| crate::zip::pack(&p, f)) else {
            let _ = fs::remove_dir_all(&u.dir);
            return 1;
        };
        self.made.push(u.dir);
        *l += &format!("{n}.zip\t{}\n", fs::metadata(&z).map_or(0, |m| m.len()));
        self.files.push(z);
        k.min(60_000) as u16
    }
    /// 中身のひと切れ。画像は 65535 番
    fn part(&mut self, n: u16, at: u64) -> Option<Vec<u8>> {
        let mut b = [&[6u8][..], &n.to_le_bytes(), &at.to_le_bytes()].concat();
        if n == u16::MAX {
            let a = (at as usize).min(self.pic.len());
            b.extend_from_slice(&self.pic[a..(a + PART as usize).min(self.pic.len())]);
            return Some(b);
        }
        if self.open.as_ref().is_none_or(|o| o.0 != n) {
            let p = self.files.get(n as usize)?;
            self.open = Some((n, os::as_user(|| File::open(p).ok())??))
        }
        let f = &mut self.open.as_mut()?.1;
        f.seek(SeekFrom::Start(at)).ok()?;
        f.take(PART).read_to_end(&mut b).ok()?;
        Some(b)
    }
}
const NOT_USER: &str = "サインインしている人の権限になれません";
/// 受け取りの終わり。そろっていれば f に渡す
fn finish(
    up: Option<Up>,
    why: &mut String,
    f: impl FnOnce(Up) -> Result<Vec<u8>, String>,
) -> Vec<u8> {
    match up.map_or_else(|| Err(std::mem::take(why)), f) {
        Ok(m) => m,
        Err(e) => [&[5, 9][..], e.as_bytes()].concat(),
    }
}
pub fn work(r: Receiver<In>, say: impl Fn(Vec<u8>) -> bool) {
    let mut up: Option<Up> = None;
    let mut why = String::new(); // 置き場を作れなかったわけ
    let mut out = Out::default();
    for i in r {
        let m = match i {
            In::Clip(t) => vec![5, os::clip_text(&t)],
            In::Want(fresh) => out.offer(os::clip_take(fresh), false),
            In::Names => out.offer(os::clip_take(true), true),
            In::Fetch(n, at) => out
                .part(n, at)
                .unwrap_or_else(|| [&[7u8][..], &n.to_le_bytes()].concat()),
            In::Begin(size, name) => {
                let first = up.is_none();
                if first {
                    why.clear()
                }
                let root = if first { os::inbox() } else { None };
                let done = os::as_user(|| {
                    if first {
                        match Up::new(root) {
                            Ok(u) => up = Some(u),
                            Err(e) => why = e,
                        }
                    }
                    if let Some(u) = &mut up {
                        u.begin(size, &name)
                    }
                });
                if done.is_none() {
                    why = NOT_USER.into()
                }
                continue;
            }
            In::Data(d) => {
                if let Some(u) = &mut up {
                    u.data(&d)
                }
                continue;
            }
            In::End => finish(up.take(), &mut why, |u| {
                let v = os::as_user(|| u.end()).ok_or(NOT_USER)??;
                if os::clip_files(&v) {
                    Ok(vec![5, 4])
                } else {
                    Err("クリップボードに入れられません".into())
                }
            }),
            In::EndPic => finish(up.take(), &mut why, |u| {
                let d = u.dir.clone();
                let p = os::as_user(|| {
                    let r = u
                        .end()
                        .and_then(|v| fs::read(&v[0]).map_err(|e| e.to_string()));
                    let _ = fs::remove_dir_all(d);
                    r
                })
                .ok_or(NOT_USER)??;
                if os::clip_image(&p) {
                    Ok(vec![5, 2])
                } else {
                    Err("画像として入れられません".into())
                }
            }),
            _ => continue,
        };
        if !say(m) {
            break;
        }
    }
    out.sweep();
    if let Some(u) = up {
        os::as_user(|| fs::remove_dir_all(&u.dir));
    } // 途中で切れた物は残さない
}
#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        for (a, b) in [
            ("a.txt", "a.txt"),
            ("../../x", "x"),
            ("C:\\w\\y.exe", "y.exe"),
            ("..", "file"),
            ("", "file"),
            ("con.txt", "_con.txt"),
            ("a:b?.txt. ", "a_b_.txt"),
            ("日本 語.pdf", "日本 語.pdf"),
            ("COM1", "_COM1"),
            (".bashrc", ".bashrc"),
        ] {
            assert_eq!(tsunagu_net::safe(a), b)
        }
    }
}
