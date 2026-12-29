//! 字の形を自分で読んで描く（字の部品＝FreeType・Pango などは使わない）。机に入っている字のファイル（OpenType の CFF と、TrueType の glyf）から線を読み、なめらかに塗る
//! 並べ方は左から右に 1 字ずつ。日本語と英数字の短い文に使う
use std::path::{Path, PathBuf};
type P2 = (f32, f32);
/// 塗る線。もう点に開いてある（曲がりも短い直線にして持つ）
#[derive(Default, Clone)]
pub struct Shape {
    pub loops: Vec<Vec<P2>>,
}
impl Shape {
    pub fn start(&mut self, p: P2) {
        self.loops.push(vec![p])
    }
    fn last(&self) -> P2 {
        self.loops
            .last()
            .and_then(|l| l.last())
            .copied()
            .unwrap_or((0.0, 0.0))
    }
    pub fn line(&mut self, p: P2) {
        if let Some(l) = self.loops.last_mut() {
            l.push(p)
        }
    }
    pub fn curve(&mut self, a: P2, b: P2, c: P2) {
        let s = self.last();
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            let f = |s: f32, a: f32, b: f32, c: f32| {
                u * u * u * s + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * c
            };
            self.line((f(s.0, a.0, b.0, c.0), f(s.1, a.1, b.1, c.1)))
        }
    }
    fn bend(&mut self, a: P2, c: P2) {
        let s = self.last();
        let m = |p: f32, q: f32| p + (q - p) * 2.0 / 3.0;
        self.curve((m(s.0, a.0), m(s.1, a.1)), (m(c.0, a.0), m(c.1, a.1)), c)
    }
    /// 角の丸い四角
    pub fn round(x: f32, y: f32, w: f32, h: f32, r: f32) -> Shape {
        let r = r.min(w / 2.0).min(h / 2.0);
        let k = r * 0.4477;
        let mut s = Shape::default();
        s.start((x + r, y));
        s.line((x + w - r, y));
        s.curve((x + w - k, y), (x + w, y + k), (x + w, y + r));
        s.line((x + w, y + h - r));
        s.curve((x + w, y + h - k), (x + w - k, y + h), (x + w - r, y + h));
        s.line((x + r, y + h));
        s.curve((x + k, y + h), (x, y + h - k), (x, y + h - r));
        s.line((x, y + r));
        s.curve((x, y + k), (x + k, y), (x + r, y));
        s
    }
    fn put(&mut self, o: &Shape, m: [f32; 6]) {
        for l in &o.loops {
            self.loops.push(
                l.iter()
                    .map(|p| {
                        (
                            m[0] * p.0 + m[2] * p.1 + m[4],
                            m[1] * p.0 + m[3] * p.1 + m[5],
                        )
                    })
                    .collect(),
            )
        }
    }
}

/// 描く板（BGRX）
pub struct Board {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}
impl Board {
    pub fn new(w: usize, h: usize, c: u32) -> Board {
        Board {
            w,
            h,
            px: [c as u8, (c >> 8) as u8, (c >> 16) as u8, 0].repeat(w * h),
        }
    }
    /// 線の内側を、色 c（0xRRGGBB）で塗る。ふちは、ますに掛かった広さの分だけ混ぜる
    pub fn fill(&mut self, s: &Shape, c: u32) {
        let (mut a, mut b) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for p in s.loops.iter().flatten() {
            if !p.0.is_finite() || !p.1.is_finite() {
                return;
            }
            a = (a.0.min(p.0), a.1.min(p.1));
            b = (b.0.max(p.0), b.1.max(p.1))
        }
        let lim = |v: f32, n: usize| v.clamp(0.0, n as f32) as usize;
        let (x0, y0, x1, y1) = (
            lim(a.0.floor(), self.w),
            lim(a.1.floor(), self.h),
            lim(b.0.ceil(), self.w),
            lim(b.1.ceil(), self.h),
        );
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // 行ごとに「ここから右が、どれだけ増えるか」を足し込み、左から足し上げると広さになる
        let (w, h) = (x1 - x0, y1 - y0);
        let n = w + 2;
        let mut acc = vec![0f32; n * h];
        for l in &s.loops {
            for i in 0..l.len() {
                let (p, q) = (l[i], l[(i + 1) % l.len()]);
                let f = |p: P2| (p.0 - x0 as f32, p.1 - y0 as f32);
                edge(&mut acc, w, h, f(p), f(q))
            }
        }
        let k = [c as u8, (c >> 8) as u8, (c >> 16) as u8];
        for y in 0..h {
            let mut t = 0.0;
            for x in 0..w {
                t += acc[y * n + x];
                let v = (t.abs().min(1.0) * 256.0) as i32;
                if v > 0 {
                    let o = ((y + y0) * self.w + x + x0) * 4;
                    for i in 0..3 {
                        let d = self.px[o + i] as i32;
                        self.px[o + i] = (d + ((k[i] as i32 - d) * v >> 8)) as u8
                    }
                }
            }
        }
    }
}
/// 1 本の線が、行ごとにどのますをどれだけ区切るか
fn edge(acc: &mut [f32], w: usize, h: usize, p: P2, q: P2) {
    if p.1 == q.1 {
        return;
    }
    let (dir, p, q) = if p.1 < q.1 { (1.0, p, q) } else { (-1.0, q, p) };
    let k = (q.0 - p.0) / (q.1 - p.1);
    let mut x = p.0;
    if p.1 < 0.0 {
        x -= p.1 * k
    }
    let n = w + 2;
    for y in p.1.max(0.0) as usize..h.min(q.1.max(0.0).ceil() as usize) {
        let d = (y as f32 + 1.0).min(q.1) - (y as f32).max(p.1);
        let next = x + k * d;
        let g = d * dir;
        let c = |v: f32| v.clamp(0.0, w as f32);
        let (a, b) = if x < next {
            (c(x), c(next))
        } else {
            (c(next), c(x))
        };
        let l = &mut acc[y * n..][..n];
        let (i, e) = (a.floor(), b.ceil());
        let j = i as usize;
        if e <= i + 1.0 {
            let m = (a + b) / 2.0 - i;
            l[j] += g * (1.0 - m);
            l[j + 1] += g * m
        } else {
            let s = 1.0 / (b - a);
            let f = a - i;
            let first = 0.5 * s * (1.0 - f) * (1.0 - f);
            let r = b - e + 1.0;
            let last = 0.5 * s * r * r;
            l[j] += g * first;
            let e = e as usize;
            if e == j + 2 {
                l[j + 1] += g * (1.0 - first - last)
            } else {
                let second = s * (1.5 - f);
                l[j + 1] += g * (second - first);
                for t in &mut l[j + 2..e - 1] {
                    *t += g * s
                }
                let u = second + (e - j - 3) as f32 * s;
                l[e - 1] += g * (1.0 - u - last)
            }
            l[e] += g * last
        }
        x = next
    }
}

/// ファイルの中を読む。はみ出したら None（壊れたファイルで落ちない）
fn n16(d: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_be_bytes(d.get(i..i.checked_add(2)?)?.try_into().ok()?) as usize)
}
fn i16(d: &[u8], i: usize) -> Option<f32> {
    Some(n16(d, i)? as u16 as i16 as f32)
}
fn n32(d: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
}
enum Kind {
    Glyf {
        loca: &'static [u8],
        glyf: &'static [u8],
        long: bool,
    },
    Cff {
        d: &'static [u8],
        chars: Index,
        global: Index,
        local: Vec<Index>,
        pick: Option<usize>,
    },
}
#[derive(Clone, Copy)]
struct Index {
    at: usize,
    n: usize,
    size: usize,
}
impl Index {
    fn none() -> Index {
        Index {
            at: 0,
            n: 0,
            size: 1,
        }
    }
    pub(crate) fn new(d: &[u8], at: usize) -> Option<(Index, usize)> {
        let n = n16(d, at)?;
        if n == 0 {
            return Some((Index::none(), at + 2));
        }
        let i = Index {
            at,
            n,
            size: *d.get(at + 2)? as usize,
        };
        if !(1..=4).contains(&i.size) {
            return None;
        }
        let e = i.off(d, n)?;
        Some((i, e))
    }
    fn off(&self, d: &[u8], k: usize) -> Option<usize> {
        let p = self.at + 3 + k * self.size;
        let v = d
            .get(p..p + self.size)?
            .iter()
            .fold(0usize, |a, b| a << 8 | *b as usize);
        (self.at + 2 + (self.n + 1) * self.size).checked_add(v)
    }
    fn get<'a>(&self, d: &'a [u8], k: usize) -> Option<&'a [u8]> {
        if k >= self.n {
            return None;
        }
        d.get(self.off(d, k)?..self.off(d, k + 1)?)
    }
}
/// CFF の表（番号 → 数の並び）
fn dict(d: &[u8]) -> Vec<(u16, Vec<f64>)> {
    let (mut o, mut v, mut i) = (vec![], vec![], 0);
    let b = |i: usize| d.get(i).copied().unwrap_or(0) as i32;
    while i < d.len() {
        let c = b(i);
        i += 1;
        match c {
            0..=21 => {
                let k = if c == 12 {
                    i += 1;
                    1200 + b(i - 1) as u16
                } else {
                    c as u16
                };
                o.push((k, std::mem::take(&mut v)))
            }
            28 => {
                v.push(((b(i) << 8 | b(i + 1)) as i16) as f64);
                i += 2
            }
            29 => {
                v.push((b(i) << 24 | b(i + 1) << 16 | b(i + 2) << 8 | b(i + 3)) as f64);
                i += 4
            }
            30 => {
                while i < d.len() {
                    i += 1;
                    if b(i - 1) & 15 == 15 {
                        break;
                    }
                }
                v.push(0.0)
            }
            32..=246 => v.push((c - 139) as f64),
            247..=250 => {
                v.push(((c - 247) * 256 + b(i) + 108) as f64);
                i += 1
            }
            251..=254 => {
                v.push((-(c - 251) * 256 - b(i) - 108) as f64);
                i += 1
            }
            _ => (),
        }
    }
    o
}
pub struct Face {
    kind: Kind,
    map: Vec<(&'static [u8], bool)>,
    wide: &'static [u8],
    many: usize,
    em: f32,
    pub up: f32,
    pub down: f32,
}
impl Face {
    /// 机に入っている日本語の字から、使える物を 1 つ。bold なら太い物を先に。知っている名前が無ければ、「あ」と「A」の形を持つ物を全部の中から探す
    pub fn find(bold: bool) -> Option<Face> {
        const N: [&str; 8] = [
            "NotoSansCJK-Regular.ttc",
            "NotoSansCJKjp-Regular.otf",
            "NotoSansJP-Regular.otf",
            "NotoSansJP-Regular.ttf",
            "ipagp.ttf",
            "ipag.ttf",
            "TakaoPGothic.ttf",
            "VL-PGothic-Regular.ttf",
        ];
        let mut v = vec![];
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        for r in [
            PathBuf::from("/usr/share/fonts"),
            "/usr/local/share/fonts".into(),
            home.join(".local/share/fonts"),
            home.join(".fonts"),
        ] {
            walk(&r, 0, &mut v)
        }
        let want = |n: &str| v.iter().find(|p| p.file_name().is_some_and(|f| f == n));
        if bold {
            for n in &N[..4] {
                if let Some(f) = want(&n.replace("Regular", "Bold")).and_then(|p| Face::open(p)) {
                    return Some(f);
                }
            }
        }
        if let Some(f) = N.iter().find_map(|n| want(n).and_then(|p| Face::open(p))) {
            return Some(f);
        }
        static ANY: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
        let p = ANY.get_or_init(|| {
            v.sort_by_key(|p| {
                let n = p.to_string_lossy().to_ascii_lowercase();
                (
                    n.contains("serif") || n.contains("mincho"),
                    !(n.contains("regular") || n.contains("medium")),
                    n.len(),
                )
            });
            v.iter()
                .filter(|p| {
                    p.extension().is_some_and(|e| {
                        ["ttf", "otf", "ttc"]
                            .contains(&&e.to_string_lossy().to_ascii_lowercase()[..])
                    })
                })
                .find(|p| {
                    Face::open(p).is_some_and(|f| {
                        ['あ', '開', 'A'].iter().all(|c| {
                            let g = f.id(*c);
                            g != 0 && f.shape(g).is_some_and(|s| !s.loops.is_empty())
                        })
                    })
                })
                .cloned()
        });
        p.as_ref().and_then(|p| Face::open(p))
    }
    pub fn open(p: &Path) -> Option<Face> {
        Face::new(map(p)?)
    }
    pub fn new(d: &'static [u8]) -> Option<Face> {
        let o = if d.get(..4)? == b"ttcf" {
            n32(d, 12)?
        } else {
            0
        };
        let t = |k: &[u8; 4]| {
            (0..n16(d, o + 4)?)
                .map(|i| o + 12 + i * 16)
                .find(|i| d.get(*i..i + 4) == Some(k))
                .and_then(|i| {
                    let a = n32(d, i + 8)?;
                    d.get(a..a.checked_add(n32(d, i + 12)?)?)
                })
        };
        let (head, hhea, cmap) = (t(b"head")?, t(b"hhea")?, t(b"cmap")?);
        let em = n16(head, 18)? as f32;
        if em < 16.0 {
            return None;
        }
        let mut map: Vec<(usize, &[u8], bool)> = (0..n16(cmap, 2)?)
            .filter_map(|i| {
                let e = 4 + i * 8;
                let s = cmap.get(n32(cmap, e + 4)?..)?;
                let k = (n16(cmap, e)?, n16(cmap, e + 2)?);
                if !matches!(k, (0, 0..=4 | 6) | (3, 1 | 10)) {
                    return None;
                }
                match n16(s, 0)? {
                    12 => Some((0, s, true)),
                    4 => Some((1, s, false)),
                    _ => None,
                }
            })
            .collect();
        map.sort_by_key(|x| x.0);
        if map.is_empty() {
            return None;
        }
        let kind = if let Some(c) = t(b"CFF ") {
            cff(c)?
        } else {
            Kind::Glyf {
                loca: t(b"loca")?,
                glyf: t(b"glyf")?,
                long: n16(head, 50)? != 0,
            }
        };
        Some(Face {
            kind,
            map: map.into_iter().map(|x| (x.1, x.2)).collect(),
            wide: t(b"hmtx")?,
            many: n16(hhea, 34)?.max(1),
            em,
            up: i16(hhea, 4)? / em,
            down: -i16(hhea, 6)? / em,
        })
    }
    fn id(&self, c: char) -> usize {
        let c = c as usize;
        self.map
            .iter()
            .find_map(|(s, long)| {
                (if *long {
                    (|| {
                        let (mut a, mut b) = (0, n32(s, 12)?.min(s.len() / 12));
                        while a < b {
                            let m = (a + b) / 2;
                            let g = 16 + m * 12;
                            let (x, y) = (n32(s, g)?, n32(s, g + 4)?);
                            if c < x {
                                b = m
                            } else if c > y {
                                a = m + 1
                            } else {
                                return Some(n32(s, g + 8)? + c - x);
                            }
                        }
                        None
                    })()
                } else {
                    (|| {
                        let n = n16(s, 6)? / 2;
                        for i in 0..n {
                            if n16(s, 14 + i * 2)? >= c {
                                let a = n16(s, 16 + (n + i) * 2)?;
                                if a > c {
                                    return None;
                                }
                                let (d, r) =
                                    (n16(s, 16 + (2 * n + i) * 2)?, n16(s, 16 + (3 * n + i) * 2)?);
                                return if r == 0 {
                                    Some((c + d) & 0xffff)
                                } else {
                                    match n16(s, 16 + (3 * n + i) * 2 + r + (c - a) * 2)? {
                                        0 => None,
                                        g => Some((g + d) & 0xffff),
                                    }
                                };
                            }
                        }
                        None
                    })()
                })
                .filter(|g| *g != 0)
            })
            .unwrap_or(0)
    }
    fn step(&self, g: usize) -> f32 {
        n16(self.wide, g.min(self.many - 1) * 4).unwrap_or(0) as f32 / self.em
    }
    /// 大きさ n で書いたときの幅
    pub fn width(&self, t: &str, n: f32) -> f32 {
        t.chars().map(|c| self.step(self.id(c))).sum::<f32>() * n
    }
    /// 幅に入りきらなければ、終わりを … にする
    pub fn fit(&self, t: &str, n: f32, w: f32) -> String {
        if self.width(t, n) <= w {
            return t.into();
        }
        let mut s: Vec<char> = t.chars().collect();
        while s.pop().is_some() {
            let o = s.iter().collect::<String>() + "…";
            if self.width(&o, n) <= w {
                return o;
            }
        }
        String::new()
    }
    /// (x, y) は 1 字目の左と、字の足の高さ
    pub fn say(&self, b: &mut Board, x: f32, y: f32, n: f32, t: &str, c: u32) {
        let k = n / self.em;
        let mut x = x;
        for ch in t.chars() {
            let g = self.id(ch);
            if let Some(s) = self.shape(g) {
                let mut o = Shape::default();
                o.put(&s, [k, 0.0, 0.0, -k, x, y]);
                b.fill(&o, c)
            }
            x += self.step(g) * n
        }
    }
    fn shape(&self, g: usize) -> Option<Shape> {
        let mut s = Shape::default();
        match &self.kind {
            Kind::Glyf { .. } => self.glyf(g, 0, &mut s)?,
            Kind::Cff {
                d,
                chars,
                global,
                local,
                pick,
            } => {
                let k = match pick {
                    Some(p) => choose(d, *p, g)?,
                    None => 0,
                };
                let mut r = Run {
                    s: &mut s,
                    d,
                    g: *global,
                    l: local.get(k).copied().unwrap_or(Index::none()),
                    v: vec![],
                    p: (0.0, 0.0),
                    hints: 0,
                    wide: false,
                    left: 200_000,
                };
                r.go(chars.get(d, g)?, 0)?;
            }
        }
        Some(s)
    }
    fn glyf(&self, g: usize, deep: u8, out: &mut Shape) -> Option<()> {
        let Kind::Glyf { loca, glyf, long } = &self.kind else {
            return None;
        };
        let at = |i: usize| {
            if *long {
                n32(loca, i * 4)
            } else {
                n16(loca, i * 2).map(|v| v * 2)
            }
        };
        let (a, b) = (at(g)?, at(g + 1)?);
        if a == b {
            return Some(());
        }
        let d = glyf.get(a..b)?;
        let n = i16(d, 0)?;
        if n < 0.0 {
            if deep > 5 {
                return None;
            }
            let mut i = 10;
            loop {
                let (f, k) = (n16(d, i)?, n16(d, i + 2)?);
                i += 4;
                let (x, y) = if f & 1 != 0 {
                    i += 4;
                    (i16(d, i - 4)?, i16(d, i - 2)?)
                } else {
                    i += 2;
                    (*d.get(i - 2)? as i8 as f32, *d.get(i - 1)? as i8 as f32)
                };
                let mut q = || {
                    i += 2;
                    i16(d, i - 2).map(|v| v / 16384.0)
                };
                let m = if f & 8 != 0 {
                    let s = q()?;
                    [s, 0.0, 0.0, s]
                } else if f & 64 != 0 {
                    [q()?, 0.0, 0.0, q()?]
                } else if f & 128 != 0 {
                    [q()?, q()?, q()?, q()?]
                } else {
                    [1.0, 0.0, 0.0, 1.0]
                };
                let mut s = Shape::default();
                self.glyf(k, deep + 1, &mut s)?;
                let (x, y) = if f & 2 != 0 { (x, y) } else { (0.0, 0.0) };
                out.put(&s, [m[0], m[1], m[2], m[3], x, y]);
                if f & 32 == 0 {
                    return Some(());
                }
            }
        }
        let n = n as usize;
        if n == 0 {
            return Some(());
        }
        let ends: Vec<usize> = (0..n).map(|i| n16(d, 10 + i * 2)).collect::<Option<_>>()?;
        let all = ends[n - 1] + 1;
        let mut i = 10 + n * 2;
        i += 2 + n16(d, i)?;
        let mut f = vec![];
        while f.len() < all {
            let b = *d.get(i)?;
            i += 1;
            f.push(b);
            if b & 8 != 0 {
                for _ in 0..*d.get(i)? {
                    f.push(b)
                }
                i += 1
            }
        }
        f.truncate(all);
        let mut axis = |short: u8, same: u8| -> Option<Vec<f32>> {
            let mut v = 0.0;
            f.iter()
                .map(|b| {
                    if b & short != 0 {
                        let k = *d.get(i)? as f32;
                        i += 1;
                        v += if b & same != 0 { k } else { -k }
                    } else if b & same == 0 {
                        v += i16(d, i)?;
                        i += 2
                    }
                    Some(v)
                })
                .collect()
        };
        let xs = axis(2, 16)?;
        let ys = axis(4, 32)?;
        let mut a = 0;
        for e in ends {
            if e < a || e >= all {
                return None;
            }
            let p: Vec<(P2, bool)> = (a..=e).map(|i| ((xs[i], ys[i]), f[i] & 1 != 0)).collect();
            a = e + 1;
            let mid = |a: P2, b: P2| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let k = p.len();
            let s = p.iter().position(|x| x.1);
            let first = s.map_or_else(|| mid(p[0].0, p[k - 1].0), |i| p[i].0);
            out.start(first);
            let mut c: Option<P2> = None;
            for j in 0..k {
                let (q, on) = p[(s.map_or(0, |i| i + 1) + j) % k];
                match (on, c) {
                    (true, None) => out.line(q),
                    (true, Some(h)) => {
                        out.bend(h, q);
                        c = None
                    }
                    (false, None) => c = Some(q),
                    (false, Some(h)) => {
                        out.bend(h, mid(h, q));
                        c = Some(q)
                    }
                }
            }
            if let Some(h) = c {
                out.bend(h, first)
            }
        }
        Some(())
    }
}
fn walk(p: &Path, n: u8, o: &mut Vec<PathBuf>) {
    if n > 6 || o.len() > 20_000 {
        return;
    }
    let Ok(l) = std::fs::read_dir(p) else { return };
    for e in l.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, n + 1, o)
        } else {
            o.push(p)
        }
    }
}
/// 字のファイルは大きい（20 MB ほど）ので、全部は読まず、見た所だけ読まれるようにする。閉じるまで置いたまま
fn map(p: &Path) -> Option<&'static [u8]> {
    use std::os::fd::AsRawFd;
    extern "C" {
        fn mmap(a: usize, n: usize, p: i32, f: i32, d: i32, o: i64) -> *mut u8;
    }
    let f = std::fs::File::open(p).ok()?;
    let n = f.metadata().ok()?.len() as usize;
    if n == 0 {
        return None;
    }
    unsafe {
        let a = mmap(0, n, 1, 2, f.as_raw_fd(), 0);
        if a as isize == -1 {
            None
        } else {
            Some(std::slice::from_raw_parts(a, n))
        }
    }
}
fn cff(d: &'static [u8]) -> Option<Kind> {
    let (_, e) = Index::new(d, *d.get(2)? as usize)?;
    let (tops, e) = Index::new(d, e)?;
    let (_, e) = Index::new(d, e)?;
    let (global, _) = Index::new(d, e)?;
    let top = dict(tops.get(d, 0)?);
    let val = |t: &[(u16, Vec<f64>)], k: u16| t.iter().find(|x| x.0 == k).map(|x| x.1.clone());
    let one = |k: u16| val(&top, k).and_then(|v| v.first().map(|x| *x as usize));
    let chars = Index::new(d, one(17)?)?.0;
    let subs = |t: &[(u16, Vec<f64>)]| -> Index {
        (|| {
            let v = val(t, 18)?;
            let (n, at) = (*v.first()? as usize, *v.get(1)? as usize);
            let o = *val(&dict(d.get(at..at.checked_add(n)?)?), 19)?.first()? as usize;
            Some(Index::new(d, at + o)?.0)
        })()
        .unwrap_or(Index::none())
    };
    let (local, pick) = match one(1236) {
        Some(a) => {
            let l = Index::new(d, a)?.0;
            (
                (0..l.n)
                    .map(|i| l.get(d, i).map_or(Index::none(), |x| subs(&dict(x))))
                    .collect(),
                one(1237),
            )
        }
        None => (vec![subs(&top)], None),
    };
    Some(Kind::Cff {
        d,
        chars,
        global,
        local,
        pick,
    })
}
/// どの組の小道具（subr）を使う字か
fn choose(d: &[u8], p: usize, g: usize) -> Option<usize> {
    match d.get(p)? {
        0 => Some(*d.get(p + 1 + g)? as usize),
        3 => {
            let (mut a, mut b) = (0, n16(d, p + 1)?);
            while b - a > 1 {
                let m = (a + b) / 2;
                if n16(d, p + 3 + m * 3)? <= g {
                    a = m
                } else {
                    b = m
                }
            }
            Some(*d.get(p + 5 + a * 3)? as usize)
        }
        _ => None,
    }
}
/// 字の形の命令（Type 2）を動かす
struct Run<'a> {
    s: &'a mut Shape,
    d: &'a [u8],
    g: Index,
    l: Index,
    v: Vec<f32>,
    p: P2,
    hints: usize,
    wide: bool,
    left: u32,
}
impl Run<'_> {
    fn to(&mut self, x: f32, y: f32) {
        self.p = (self.p.0 + x, self.p.1 + y)
    }
    fn line(&mut self, x: f32, y: f32) {
        self.to(x, y);
        self.s.line(self.p)
    }
    fn curve(&mut self, v: [f32; 6]) {
        self.to(v[0], v[1]);
        let a = self.p;
        self.to(v[2], v[3]);
        let b = self.p;
        self.to(v[4], v[5]);
        self.s.curve(a, b, self.p)
    }
    /// 始めの命令だけ、頭に字の幅が付いていることがある
    fn head(&mut self, odd: bool) {
        if !self.wide {
            self.wide = true;
            if odd && !self.v.is_empty() {
                self.v.remove(0);
            }
        }
    }
    fn hint(&mut self) {
        self.head(self.v.len() % 2 == 1);
        self.hints += self.v.len() / 2;
        self.v.clear()
    }
    /// true なら、この字は終わり
    fn go(&mut self, c: &[u8], deep: u8) -> Option<bool> {
        if deep > 10 {
            return None;
        }
        let mut i = 0;
        let at = |i: usize| c.get(i).map(|b| *b as i32);
        while i < c.len() {
            self.left = self.left.checked_sub(1)?;
            let o = c[i];
            i += 1;
            match o {
                28 => {
                    self.v.push(i16(c, i)?);
                    i += 2;
                    continue;
                }
                32..=246 => {
                    self.v.push(o as f32 - 139.0);
                    continue;
                }
                247..=250 => {
                    self.v.push(((o as i32 - 247) * 256 + at(i)? + 108) as f32);
                    i += 1;
                    continue;
                }
                251..=254 => {
                    self.v.push((-(o as i32 - 251) * 256 - at(i)? - 108) as f32);
                    i += 1;
                    continue;
                }
                255 => {
                    self.v.push(n32(c, i)? as u32 as i32 as f32 / 65536.0);
                    i += 4;
                    continue;
                }
                10 | 29 => {
                    let x = if o == 10 { self.l } else { self.g };
                    let k = self.v.pop()? as i32
                        + if x.n < 1240 {
                            107
                        } else if x.n < 33900 {
                            1131
                        } else {
                            32768
                        };
                    let d = self.d;
                    if self.go(x.get(d, usize::try_from(k).ok()?)?, deep + 1)? {
                        return Some(true);
                    }
                    continue;
                }
                11 => return Some(false),
                14 => return Some(true),
                1 | 3 | 18 | 23 => {
                    self.hint();
                    continue;
                }
                19 | 20 => {
                    self.hint();
                    i += self.hints.div_ceil(8);
                    continue;
                }
                21 => {
                    self.head(self.v.len() > 2);
                    let n = self.v.len();
                    let (x, y) = (*self.v.get(n.checked_sub(2)?)?, self.v[n - 1]);
                    self.to(x, y);
                    self.s.start(self.p)
                }
                22 | 4 => {
                    self.head(self.v.len() > 1);
                    let k = *self.v.last()?;
                    if o == 22 {
                        self.to(k, 0.0)
                    } else {
                        self.to(0.0, k)
                    }
                    self.s.start(self.p)
                }
                5 => {
                    for p in std::mem::take(&mut self.v).chunks_exact(2) {
                        self.line(p[0], p[1])
                    }
                }
                6 | 7 => {
                    for (k, p) in std::mem::take(&mut self.v).into_iter().enumerate() {
                        if (o == 6) == (k % 2 == 0) {
                            self.line(p, 0.0)
                        } else {
                            self.line(0.0, p)
                        }
                    }
                }
                8 => {
                    for p in std::mem::take(&mut self.v).chunks_exact(6) {
                        self.curve(p.try_into().ok()?)
                    }
                }
                24 => {
                    let v = std::mem::take(&mut self.v);
                    let n = v.len().checked_sub(2)?;
                    for p in v[..n].chunks_exact(6) {
                        self.curve(p.try_into().ok()?)
                    }
                    self.line(v[n], v[n + 1])
                }
                25 => {
                    let v = std::mem::take(&mut self.v);
                    let n = v.len().checked_sub(6)?;
                    for p in v[..n].chunks_exact(2) {
                        self.line(p[0], p[1])
                    }
                    self.curve(v[n..].try_into().ok()?)
                }
                26 | 27 => {
                    let v = std::mem::take(&mut self.v);
                    let (mut x, r) = if v.len() % 4 == 1 {
                        (v[0], &v[1..])
                    } else {
                        (0.0, &v[..])
                    };
                    for p in r.chunks_exact(4) {
                        self.curve(if o == 26 {
                            [x, p[0], p[1], p[2], 0.0, p[3]]
                        } else {
                            [p[0], x, p[1], p[2], p[3], 0.0]
                        });
                        x = 0.0
                    }
                }
                30 | 31 => {
                    let v = std::mem::take(&mut self.v);
                    let mut flat = o == 31;
                    let n = v.len() / 4;
                    for (k, p) in v.chunks_exact(4).enumerate() {
                        let e = if k + 1 == n && v.len() % 4 == 1 {
                            v[v.len() - 1]
                        } else {
                            0.0
                        };
                        self.curve(if flat {
                            [p[0], 0.0, p[1], p[2], e, p[3]]
                        } else {
                            [0.0, p[0], p[1], p[2], p[3], e]
                        });
                        flat = !flat
                    }
                }
                12 => {
                    let k = at(i)?;
                    i += 1;
                    let v = std::mem::take(&mut self.v);
                    let g = |i: usize| v.get(i).copied().unwrap_or(0.0);
                    match k {
                        34 => {
                            self.curve([g(0), 0.0, g(1), g(2), g(3), 0.0]);
                            self.curve([g(4), 0.0, g(5), -g(2), g(6), 0.0])
                        }
                        35 => {
                            self.curve([g(0), g(1), g(2), g(3), g(4), g(5)]);
                            self.curve([g(6), g(7), g(8), g(9), g(10), g(11)])
                        }
                        36 => {
                            self.curve([g(0), g(1), g(2), g(3), g(4), 0.0]);
                            self.curve([g(5), 0.0, g(6), g(7), g(8), -(g(1) + g(3) + g(7))])
                        }
                        37 => {
                            let (x, y) = (
                                g(0) + g(2) + g(4) + g(6) + g(8),
                                g(1) + g(3) + g(5) + g(7) + g(9),
                            );
                            let (a, b) = if x.abs() > y.abs() {
                                (g(10), -y)
                            } else {
                                (-x, g(10))
                            };
                            self.curve([g(0), g(1), g(2), g(3), g(4), g(5)]);
                            self.curve([g(6), g(7), g(8), g(9), a, b])
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            }
            self.v.clear()
        }
        Some(false)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sum(b: &Board) -> f64 {
        b.px.chunks(4).map(|p| p[0] as f64 / 255.0).sum()
    }
    #[test]
    fn areas() {
        let mut b = Board::new(40, 40, 0);
        let mut s = Shape::default();
        s.start((3.25, 4.5));
        s.line((20.75, 4.5));
        s.line((20.75, 30.0));
        s.line((3.25, 30.0));
        b.fill(&s, 0xffffff);
        assert!((sum(&b) - 17.5 * 25.5).abs() < 3.0, "{}", sum(&b));
        let mut b = Board::new(60, 60, 0);
        b.fill(&Shape::round(5.0, 5.0, 40.0, 40.0, 20.0), 0xffffff);
        assert!(
            (sum(&b) - std::f64::consts::PI * 400.0).abs() < 12.0,
            "{}",
            sum(&b)
        );
        let mut t = Shape::default();
        t.start((-30.0, -10.0));
        t.line((90.0, 20.0));
        t.line((10.0, 95.0));
        b.fill(&t, 0xffffff)
    }
    #[test]
    fn any_japanese_font() {
        let mut v = vec![];
        walk(Path::new("/usr/share/fonts"), 0, &mut v);
        for p in v.iter().filter(|p| p.to_string_lossy().contains("CJK-")) {
            let f = Face::open(p).unwrap();
            assert!(!f.shape(f.id('あ')).unwrap().loops.is_empty(), "{p:?}")
        }
    }
    #[test]
    fn broken_files() {
        let Some(p) = Face::find(false) else { return };
        let _ = p.shape(p.id('あ'));
        let mut v = vec![];
        walk(Path::new("/usr/share/fonts"), 0, &mut v);
        for f in v
            .iter()
            .filter(|p| p.to_string_lossy().ends_with("DejaVuSans.ttf"))
            .take(1)
        {
            let d = std::fs::read(f).unwrap();
            let mut r = 7u32;
            for _ in 0..60 {
                let mut c = d.clone();
                for _ in 0..40 {
                    r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let i = if r & 64 == 0 {
                        r as usize >> 8
                    } else {
                        r as usize >> 22
                    } % c.len();
                    c[i] = (r >> 3) as u8
                }
                let n = c.len();
                if r & 7 == 0 {
                    c.truncate(n / 2)
                }
                if let Some(f) = Face::new(Box::leak(c.into_boxed_slice())) {
                    let mut b = Board::new(64, 64, 0);
                    for g in 0..200 {
                        if let Some(s) = f.shape(g) {
                            let mut o = Shape::default();
                            o.put(&s, [0.02, 0.0, 0.0, -0.02, 5.0, 50.0]);
                            b.fill(&o, 0xffffff)
                        }
                    }
                }
            }
        }
    }
}
