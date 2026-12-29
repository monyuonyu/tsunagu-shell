//! 出力の記録。頭に「捨てた分」u64、あとは 1 件＝長さ u32 ‖ 種類 ‖ 中身。場所は、捨てた分も入れて数える（つなぎ直しても同じ数え方）
use super::*;
use std::io::{Seek, SeekFrom};

const HEAD: u64 = 8;
/// ここまで大きくなったら、古い方から捨てて半分にする
const FULL: u64 = 64 << 20;
/// 端末をはじめから見せるときに、さかのぼる量
const TAIL: u64 = 256 << 10;
const MOST: usize = 1 << 16;
pub(super) struct Log {
    f: fs::File,
    base: u64,
    pub(super) end: u64,
    full: u64,
}
/// 1 件: 次の場所・種類・中身
pub(super) type Piece = (u64, u8, Vec<u8>);
impl Log {
    pub(super) fn new(p: &Path) -> std::io::Result<Log> {
        let mut f = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(p)?;
        f.write_all(&[0; HEAD as usize])?;
        Ok(Log {
            f,
            base: 0,
            end: 0,
            full: FULL,
        })
    }
    /// 終わった命令の記録
    pub(super) fn open(p: &Path) -> std::io::Result<Log> {
        let mut f = fs::File::open(p)?;
        let mut b = [0; HEAD as usize];
        f.read_exact(&mut b)?;
        let base = u64::from_le_bytes(b);
        let end = base + f.metadata()?.len().saturating_sub(HEAD);
        Ok(Log {
            f,
            base,
            end,
            full: FULL,
        })
    }
    pub(super) fn add(&mut self, kind: u8, d: &[u8]) -> std::io::Result<()> {
        for d in d.chunks(MOST) {
            let m = [&(d.len() as u32).to_le_bytes()[..], &[kind], d].concat();
            self.f.seek(SeekFrom::Start(HEAD + self.end - self.base))?;
            self.f.write_all(&m)?;
            self.end += m.len() as u64
        }
        if self.end - self.base > self.full {
            self.halve()?
        }
        Ok(())
    }
    fn halve(&mut self) -> std::io::Result<()> {
        let at = self.after(self.end - self.full / 2);
        let mut v = vec![];
        self.f.seek(SeekFrom::Start(HEAD + at - self.base))?;
        (&mut self.f).take(self.end - at).read_to_end(&mut v)?;
        self.f.seek(SeekFrom::Start(0))?;
        self.f.write_all(&at.to_le_bytes())?;
        self.f.write_all(&v)?;
        self.f.set_len(HEAD + v.len() as u64)?;
        self.base = at;
        Ok(())
    }
    /// want 以後で、いちばん近い件の頭
    fn after(&mut self, want: u64) -> u64 {
        let mut at = self.base;
        while at < want {
            match self.head(at) {
                Some((n, _)) => at += 5 + n as u64,
                None => break,
            }
        }
        at.min(self.end)
    }
    fn head(&mut self, at: u64) -> Option<(usize, u8)> {
        if at < self.base || at + 5 > self.end {
            return None;
        }
        let mut h = [0; 5];
        self.f.seek(SeekFrom::Start(HEAD + at - self.base)).ok()?;
        self.f.read_exact(&mut h).ok()?;
        let n = u32::from_le_bytes([h[0], h[1], h[2], h[3]]) as usize;
        (n <= MOST && at + 5 + n as u64 <= self.end).then_some((n, h[4]))
    }
    /// at から見せる物の頭。端末をはじめて見るときは、終わりの近くから。戻りの 2 つ目は、間が捨てられていたか
    pub(super) fn start(&mut self, at: u64, tty: bool) -> (u64, bool) {
        match at {
            FRESH if tty => (self.after(self.end.saturating_sub(TAIL)), false),
            FRESH => (self.base, self.base > 0),
            _ if at < self.base => (self.base, true),
            _ => (at.min(self.end), false),
        }
    }
    pub(super) fn read(&mut self, at: u64) -> Option<Piece> {
        let (n, k) = self.head(at)?;
        let mut d = vec![0; n];
        self.f.read_exact(&mut d).ok()?;
        Some((at + 5 + n as u64, k, d))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_place_after_dropping() {
        let p = std::env::temp_dir().join(format!("tsh-log-{}", std::process::id()));
        let _ = fs::remove_file(&p);
        let mut l = Log::new(&p).unwrap();
        l.full = 1000;
        let mut at = vec![];
        for i in 0..100u8 {
            at.push(l.end);
            l.add(0x30, &[i; 20]).unwrap()
        }
        assert!(l.base > 0 && l.end == 2500 && l.end - l.base <= 1000);
        // 残っている物は、前に覚えた場所のまま読める
        assert_eq!(l.read(at[95]), Some((at[96], 0x30, vec![95; 20])));
        assert_eq!(l.start(at[3], false), (l.base, true));
        assert_eq!(l.start(at[99], false), (at[99], false));
        assert_eq!(l.start(l.end + 9, false), (l.end, false));
        assert_eq!(l.read(l.end), None);
        let mut m = Log::open(&p).unwrap();
        assert_eq!((m.base, m.end), (l.base, l.end));
        assert_eq!(m.read(at[99]).unwrap().2, vec![99; 20]);
        // 件の途中を指されても、おかしな大きさは読まない
        for i in l.base..l.end {
            let _ = m.read(i);
        }
        fs::remove_file(&p).unwrap()
    }
}
