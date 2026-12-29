//! 相手を足す画面の、打つ欄
/// 欄は 名前・番地・相手の鍵。at は打つ欄、pos は打つ所（何字目か）
#[derive(Default)]
pub(super) struct Form {
    pub(super) mine: String,
    pub(super) v: [String; 3],
    pub(super) at: usize,
    pub(super) pos: usize,
    pub(super) said: String,
    pub(super) bad: bool,
}
impl Form {
    pub(super) fn go(&mut self, i: usize) {
        self.at = i;
        self.pos = self.v[i].chars().count()
    }
    pub(super) fn put(&mut self, t: &str) {
        let t: Vec<char> = t
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(400)
            .collect();
        self.add(&t)
    }
    pub(super) fn add(&mut self, t: &[char]) {
        let mut v: Vec<char> = self.v[self.at].chars().collect();
        if v.len() + t.len() > 400 {
            return;
        }
        v.splice(self.pos..self.pos, t.iter().copied());
        self.pos += t.len();
        self.v[self.at] = v.into_iter().collect()
    }
    pub(super) fn cut(&mut self, i: usize) {
        let mut v: Vec<char> = self.v[self.at].chars().collect();
        if i < v.len() {
            v.remove(i);
            self.pos = self.pos.min(i);
            self.v[self.at] = v.into_iter().collect()
        }
    }
    pub(super) fn say(&mut self, m: &str, bad: bool) {
        self.said = m.into();
        self.bad = bad
    }
    /// 打たれたキー。場所の番号で見て、字は並び（sym）から読む。貼り付け（Ctrl＋V）と、済ませる・やめるは呼んだ側で扱う
    pub(super) fn key(&mut self, c: u8, st: usize, sym: impl Fn(u8, usize) -> u32) {
        let (p, q) = (sym(c, 0), sym(c, 1));
        let up = st & 1 != 0;
        match c {
            23 | 116 | 111 => {
                let back = c == 111 || c == 23 && up;
                self.go((self.at + if back { 2 } else { 1 }) % 3)
            }
            22 if self.pos > 0 => self.cut(self.pos - 1),
            22 => (),
            119 => self.cut(self.pos),
            113 => self.pos = self.pos.saturating_sub(1),
            114 => self.pos = (self.pos + 1).min(self.v[self.at].chars().count()),
            110 => self.pos = 0,
            115 => self.pos = self.v[self.at].chars().count(),
            _ if st & 12 != 0 => (),
            _ => {
                let s = if st & 16 != 0 && matches!(q, 0xffae | 0xffb0..=0xffb9) {
                    q - 0xff80
                } else {
                    let s = if up && q != 0 { q } else { p };
                    // CapsLock
                    if st & 2 != 0 && matches!(s, 0x41..=0x5a | 0x61..=0x7a) {
                        s ^ 32
                    } else {
                        s
                    }
                };
                // 円の印は、逆斜線として入れる
                let s = if s == 0xa5 { 0x5c } else { s };
                if let Some(c) = char::from_u32(s).filter(|c| (' '..='~').contains(c)) {
                    self.add(&[c]);
                    self.said.clear()
                }
            }
        }
    }
}
