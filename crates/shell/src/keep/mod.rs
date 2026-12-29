//! 残る命令と端末（tsh 名前 --keep 呼び名）。線が切れても、待つ側の tsh を入れ替えても続き、つなぎ直すと続きから見られる
//!   番人（tsh --keeper。guard.rs）… 命令を抱える別のプロセス。出力を記録（log.rs）に書き、この機械の中だけの口で待つ
//!   中継（relay.rs）… 待つ側（--serve）。頼む側と番人をつなぐ。番人がもう居なければ、記録から渡す
//!   頼む側（hold.rs）… 切れたら自分でつなぎ直し、続きの場所から受け取る
//! 置き場は serve/keep/呼び名/: about（始めた時・端末か・大きさ・だれ・命令） port（口の番号と合言葉） lock（番人が生きている間の錠） log end（終わりの番号）
use super::*;
mod guard;
mod hold;
mod log;
mod relay;
pub(crate) use guard::guard as keeper;
pub(crate) use hold::{hold, stop, table};
pub(crate) use relay::serve_kept;

/// はじめて見る（どこから、と決めない）
pub(crate) const FRESH: u64 = u64::MAX;
/// 番人と話すときの 1 通の、いちばん大きい中身
const BIG: usize = 1 << 17;

/// 命令の素性
#[derive(Debug, PartialEq, Clone)]
struct About {
    since: u64,
    tty: bool,
    size: (u16, u16),
    who: String,
    cmd: String,
}
impl About {
    fn write(&self, d: &Path) -> std::io::Result<()> {
        let (c, r) = self.size;
        let who: String = self.who.chars().filter(|c| !c.is_control()).collect();
        let t = format!(
            "{} {} {c} {r}\n{who}\n{}",
            self.since, self.tty as u8, self.cmd
        );
        whole(&d.join("about"), t.as_bytes())
    }
    fn read(d: &Path) -> Option<About> {
        let t = fs::read_to_string(d.join("about")).ok()?;
        let (head, t) = t.split_once('\n')?;
        let (who, cmd) = t.split_once('\n')?;
        let mut n = head.split(' ').map(|x| x.parse::<u64>().ok());
        let mut n = || n.next().flatten();
        Some(About {
            since: n()?,
            tty: n()? == 1,
            size: (n()? as u16, n()? as u16),
            who: who.into(),
            cmd: cmd.into(),
        })
    }
}
/// 命令のいま
#[derive(Debug, PartialEq, Clone, Copy)]
enum State {
    Live,
    Done(i32),
    /// 番人ごと居なくなった（電源が切れたなど）
    Lost,
}
fn state(d: &Path) -> State {
    let end = || {
        let t = fs::read_to_string(d.join("end")).ok()?;
        t.trim().parse().ok().map(State::Done)
    };
    if let Some(s) = end() {
        return s;
    }
    let lock = fs::OpenOptions::new().write(true).open(d.join("lock"));
    match lock.map(|f| f.try_lock()) {
        // 錠が取れた＝番人は居ない。その間に終わったのかもしれないので、もう一度だけ見る
        Ok(Ok(())) => end().unwrap_or(State::Lost),
        Ok(Err(_)) => State::Live,
        Err(_) => State::Lost,
    }
}
/// 途中まで書いた物を読ませない
fn whole(p: &Path, d: &[u8]) -> std::io::Result<()> {
    let t = p.with_extension("new");
    fs::write(&t, d)?;
    fs::rename(&t, p)
}
/// 使える呼び名か。フォルダーの名前になるので、そのまま使える字だけ
pub(crate) fn named(n: &str) -> bool {
    !n.is_empty() && n.chars().count() <= 40 && !n.starts_with('-') && safe(n) == n
}
fn root(sd: &Path) -> PathBuf {
    sd.join("keep")
}
/// 番人と話す 1 通（長さ u32 ‖ 中身）
fn send(s: &mut TcpStream, d: &[u8]) -> bool {
    let m = [&(d.len() as u32).to_le_bytes(), d].concat();
    s.write_all(&m).is_ok()
}
fn recv(s: &mut TcpStream) -> Option<Vec<u8>> {
    let mut n = [0; 4];
    s.read_exact(&mut n).ok()?;
    let n = u32::from_le_bytes(n) as usize;
    if n == 0 || n > BIG {
        return None;
    }
    let mut d = vec![0; n];
    s.read_exact(&mut d).ok()?;
    Some(d)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_about() {
        for n in ["仕事", "build-1", "a b"] {
            assert!(named(n), "{n}")
        }
        for n in [
            "",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "-x",
            "con",
            "a:b",
            "x.",
            &"あ".repeat(41),
        ] {
            assert!(!named(n), "{n}")
        }
        let d = std::env::temp_dir().join(format!("tsh-about-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let a = About {
            since: 5,
            tty: true,
            size: (80, 24),
            who: "端末\n（1）".into(),
            cmd: "a\nb 日本".into(),
        };
        a.write(&d).unwrap();
        let b = About::read(&d).unwrap();
        assert_eq!(
            (b.who.as_str(), b.cmd, b.size),
            ("端末（1）", a.cmd, a.size)
        );
        assert_eq!(state(&d), State::Lost);
        fs::write(d.join("end"), "-3").unwrap();
        assert_eq!(state(&d), State::Done(-3));
        fs::remove_dir_all(&d).unwrap()
    }
}
