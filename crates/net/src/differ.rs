//! 変わった所だけを、つながった四角にまとめて JPEG にする
use super::*;

/// 縦にずれただけの所
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shift {
    pub x: u16,
    pub from: u16,
    pub to: u16,
    pub w: u16,
    pub h: u16,
}
pub(crate) fn line(b: &[u8]) -> u64 {
    let mut h = 0x9e37_79b9_7f4a_7c15u64;
    for c in b.chunks_exact(8) {
        h = (h ^ u64::from_le_bytes(c.try_into().unwrap()))
            .wrapping_mul(0xff51_afd7_ed55_8ccd)
            .rotate_left(29)
    }
    for c in b.chunks_exact(8).remainder() {
        h = (h ^ *c as u64)
            .wrapping_mul(0xff51_afd7_ed55_8ccd)
            .rotate_left(29)
    }
    h
}
/// 粗さの段（画質の割合・縮める倍率）。0 が仕上げ
pub(crate) const ROUGH: [(u32, usize); 5] = [(100, 1), (55, 1), (75, 2), (40, 2), (45, 4)];
/// 変わった所だけを、つながった四角にまとめて JPEG にする
/// rough はマスごとの、いまの粗さ。cost は段ごとの、1 ドットあたりの大きさの見込み（バイト）。q は、仕上げに使った画質
pub struct Differ {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) old: Vec<u8>,
    pub(crate) rough: Vec<u8>,
    pub(crate) cost: [f32; 5],
    pub(crate) area: usize,
    q: u8,
}
pub const S: usize = 64;
/// 1 回に送る四角の合計の上限。見込みより大きくなったら、粗くして描き直す（1 通の上限 proto::MAX を超えると、線が切れる）
pub(crate) const HUGE: usize = 4 << 20;
impl Differ {
    pub fn new(w: usize, h: usize) -> Self {
        Differ {
            w,
            h,
            old: Vec::new(),
            rough: vec![0; w.div_ceil(S) * h.div_ceil(S)],
            cost: [0.12, 0.07, 0.035, 0.022, 0.009],
            area: 0,
            q: 0,
        }
    }
    /// スクロールを見つけ、覚えている絵の方もずらす。縦に 64 ドット幅の帯ごとに、1 行ずつの指紋を前の絵と比べ、同じ中身（次の行との組で見る。同じ行が続く絵でも、変わり目で見分けられる）がいちばん多く集まるずれを選ぶ
    pub fn shift(&mut self, px: &[u8]) -> Vec<Shift> {
        let (w, h) = (self.w, self.h);
        if self.old.len() != px.len() || h < 2 * S {
            return vec![];
        }
        let cols: Vec<usize> = (0..w).step_by(S).collect();
        let ch: Vec<usize> = cols
            .iter()
            .copied()
            .filter(|&x| {
                let n = S.min(w - x) * 4;
                (0..h)
                    .step_by(5)
                    .filter(|y| {
                        let i = (y * w + x) * 4;
                        px[i..i + n] != self.old[i..i + n]
                    })
                    .count()
                    * 5
                    > h / 6
            })
            .collect();
        if ch.len() < 3 {
            return vec![];
        } // 少ししか変わっていなければ、探すより送る方が早い
        let sum = |b: &[u8], x: usize| -> Vec<u64> {
            let n = S.min(w - x) * 4;
            (0..h)
                .map(|y| {
                    let i = (y * w + x) * 4;
                    line(&b[i..i + n])
                })
                .collect()
        };
        let (old, n) = (
            &self.old,
            std::thread::available_parallelism()
                .map_or(4, |n| n.get())
                .min(8),
        );
        let hs: Vec<(usize, Vec<u64>, Vec<u64>)> = std::thread::scope(|s| {
            let t: Vec<_> = ch
                .chunks(ch.len().div_ceil(n))
                .map(|c| {
                    s.spawn(move || {
                        c.iter()
                            .map(|&x| (x, sum(old, x), sum(px, x)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            t.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        let mut vote: std::collections::HashMap<i32, u32> = Default::default();
        for (_, a, b) in &hs {
            let once = |v: &[u64]| {
                let mut m: std::collections::HashMap<u64, i32> = Default::default();
                for (y, k) in v
                    .windows(2)
                    .map(|k| k[0].rotate_left(17) ^ k[1].wrapping_mul(0x9e37_79b9_7f4a_7c15))
                    .enumerate()
                {
                    m.entry(k).and_modify(|e| *e = -1).or_insert(y as i32);
                }
                m
            };
            let (a, b) = (once(a), once(b));
            for (k, y) in &b {
                if *y >= 0 {
                    if let Some(&z) = a.get(k) {
                        if z >= 0 && z != *y {
                            *vote.entry(y - z).or_default() += 1
                        }
                    }
                }
            }
        }
        let Some((&d, &n)) = vote.iter().max_by_key(|(d, n)| (**n, -d.abs())) else {
            return vec![];
        };
        if n < 40 {
            return vec![];
        }
        let mut r: Vec<Shift> = Vec::new();
        for (x, a, b) in &hs {
            let (mut best, mut at, mut some) = ((0, 0), None, 0);
            for y in 0..=h {
                let z = y as i32 - d;
                let same = y < h && z >= 0 && (z as usize) < h && b[y] == a[z as usize];
                if same {
                    at.get_or_insert(y);
                    some += (b[y] != a[y]) as usize
                } else if let Some(t) = at.take() {
                    if some > 16 && y - t > best.1 {
                        best = (t, y - t)
                    }
                    some = 0
                }
            }
            if best.1 >= 48 {
                let (to, k) = best;
                let s = Shift {
                    x: *x as u16,
                    from: (to as i32 - d) as u16,
                    to: to as u16,
                    w: S.min(w - x) as u16,
                    h: k as u16,
                };
                match r.last_mut() {
                    Some(l) if l.x + l.w == s.x && (l.to, l.h) == (s.to, s.h) => l.w += s.w,
                    _ => r.push(s),
                }
            }
        }
        let (cw, was) = (w.div_ceil(S), self.rough.clone());
        for s in &r {
            for cx in s.x as usize / S
                ..(s.x + s.w) as usize / S + ((s.x + s.w) as usize % S != 0) as usize
            {
                for cy in s.to as usize / S..=(s.to + s.h - 1) as usize / S {
                    let (a, b) = (
                        (cy * S).max(s.to as usize) as i32 - d,
                        ((cy + 1) * S).min((s.to + s.h) as usize) as i32 - 1 - d,
                    );
                    for c in [a, b] {
                        let i = &mut self.rough[cy * cw + cx];
                        *i = (*i).max(was[c as usize / S * cw + cx])
                    }
                }
            }
        } // 粗い所をずらしたら、行き先も粗い
        for s in &r {
            let (x, n, from, to, k) = (
                s.x as usize,
                s.w as usize * 4,
                s.from as usize,
                s.to as usize,
                s.h as usize,
            );
            let mut go = |i: usize| {
                let a = ((from + i) * w + x) * 4;
                self.old.copy_within(a..a + n, ((to + i) * w + x) * 4)
            };
            if to > from {
                (0..k).rev().for_each(&mut go)
            } else {
                (0..k).for_each(&mut go)
            }
        }
        r
    }
    /// px は上から順の BGRX。返すのは変わった四角（横につながる分は 1 つに）
    pub fn step(&mut self, px: &[u8], q: u8) -> Vec<Tile> {
        let r = self.find(px);
        let mut q = q;
        loop {
            let t = self.draw(px, &r, q, 0);
            if q <= 12 || t.iter().map(|t| t.jpg.len()).sum::<usize>() <= HUGE {
                return t;
            }
            q = q / 2 + 6
        }
    }
    /// 送ってよい量（バイト）に収まる粗さで送る。余りがあれば、前に粗く送った所を仕上げる。返す 2 つ目は、まだ粗い所が残っているか
    pub fn fit(&mut self, px: &[u8], q: u8, room: usize) -> (Vec<Tile>, bool) {
        let r = self.find(px);
        let area: usize = r.iter().map(|r| r.2 * r.3).sum();
        let cw = self.w.div_ceil(S);
        let mut lv = (0..5)
            .find(|&l| area as f32 * self.cost[l] <= room as f32)
            .unwrap_or(4);
        let mut t = self.draw(px, &r, q, lv);
        let mut used: usize = t.iter().map(|t| t.jpg.len()).sum();
        while used > HUGE && lv < 4 {
            lv += 1;
            t = self.draw(px, &r, q, lv);
            used = t.iter().map(|t| t.jpg.len()).sum()
        }
        let mut hot = vec![false; self.rough.len()];
        for r in &r {
            for x in (r.0..r.0 + r.2).step_by(S) {
                let i = r.1 / S * cw + x / S;
                self.rough[i] = lv as u8;
                hot[i] = true
            }
        }
        while used < room.min(HUGE) {
            // 大きさは見込みなので、少しずつ描いて実際の大きさで確かめる（平らな絵のあとは、見込みが小さすぎることがある）
            let left =
                (((room - used).min(room / 4 + 1) as f32 / self.cost[0]) as usize).min(128 * S * S);
            let mut v: Vec<(usize, usize, usize, usize)> = Vec::new();
            let mut sum = 0;
            let mut worst: Vec<usize> = (0..hot.len())
                .filter(|&i| self.rough[i] > 0 && !hot[i])
                .collect();
            if worst.is_empty() {
                break;
            }
            worst.sort_by_key(|&i| (std::cmp::Reverse(self.rough[i]), i));
            let mut pick = vec![];
            for i in worst {
                let (x, y) = (i % cw * S, i / cw * S);
                let a = S.min(self.w - x) * S.min(self.h - y);
                if sum + a > left
                    && !(pick.is_empty()
                        && (t.is_empty() || used + (a as f32 * self.cost[0]) as usize <= room))
                {
                    break;
                }
                sum += a;
                pick.push(i)
            }
            if pick.is_empty() {
                break;
            }
            pick.sort();
            for i in pick {
                self.rough[i] = 0;
                let (x, y) = (i % cw * S, i / cw * S);
                let (ww, hh) = (S.min(self.w - x), S.min(self.h - y));
                match v.last_mut() {
                    Some(l) if l.1 == y && l.0 + l.2 == x => l.2 += ww,
                    _ => v.push((x, y, ww, hh)),
                }
            }
            let u = self.draw(px, &v, q, 0);
            used += u.iter().map(|t| t.jpg.len()).sum::<usize>();
            t.extend(u)
        }
        let more = self.rough.iter().any(|r| *r > 0);
        (t, more)
    }
    /// 動画から戻るとき: いま出ているのは動画の粗い絵なので、全部を仕上げの対象にする
    pub fn settle(&mut self, px: &[u8]) {
        self.old = px.to_vec();
        self.rough.fill(3)
    }
    /// 頼まれた画質。上がったら、止まっている所も仕上げ直す（しないと、次に変わるまで前の画質のまま残る）
    pub fn quality(&mut self, q: u8) {
        if q > self.q {
            self.rough.iter_mut().for_each(|r| *r = (*r).max(1))
        }
        self.q = q
    }
    pub fn unfinished(&self) -> bool {
        self.old.is_empty() || self.rough.iter().any(|r| *r > 0)
    }
    /// 直前の fit・step で変わった広さの割合
    pub fn moved(&self) -> f32 {
        self.area as f32 / (self.w * self.h).max(1) as f32
    }
    fn find(&mut self, px: &[u8]) -> Vec<(usize, usize, usize, usize)> {
        let (w, h) = (self.w, self.h);
        assert_eq!(px.len(), w * h * 4);
        let all = self.old.len() != px.len();
        if all {
            self.old = vec![0; px.len()]
        }
        let mut r = Vec::new();
        for y in (0..h).step_by(S) {
            let hh = S.min(h - y);
            let mut x = 0;
            while x < w {
                let ww = S.min(w - x);
                let ch = |x: usize, ww: usize| {
                    all || (y..y + hh).any(|l| {
                        let i = (l * w + x) * 4;
                        px[i..i + ww * 4] != self.old[i..i + ww * 4]
                    })
                };
                if !ch(x, ww) {
                    x += ww;
                    continue;
                }
                let x0 = x;
                x += ww;
                while x < w && ch(x, S.min(w - x)) {
                    x += S.min(w - x)
                }
                r.push((x0, y, x - x0, hh))
            }
        }
        for &(x, y, ww, hh) in &r {
            for l in y..y + hh {
                let i = (l * w + x) * 4;
                self.old[i..i + ww * 4].copy_from_slice(&px[i..i + ww * 4])
            }
        }
        self.area = r.iter().map(|r| r.2 * r.3).sum();
        r
    }
    fn draw(
        &mut self,
        px: &[u8],
        r: &[(usize, usize, usize, usize)],
        q: u8,
        lv: usize,
    ) -> Vec<Tile> {
        if r.is_empty() {
            return vec![];
        }
        let w = self.w;
        let (k, z) = ROUGH[lv];
        let q = ((q as u32 * k / 100) as u8).max(12);
        let n = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(8);
        let c = r.len().div_ceil(n).max(1);
        let v: Vec<Tile> = std::thread::scope(|s| {
            let hs: Vec<_> = r
                .chunks(c)
                .map(|c| {
                    s.spawn(move || {
                        c.iter()
                            .map(|&(x, y, ww, hh)| Tile {
                                x: x as u16,
                                y: y as u16,
                                w: ww as u16,
                                h: hh as u16,
                                jpg: if z == 1 {
                                    jpeg::encode(px, w * 4, x, y, ww, hh, q)
                                } else {
                                    let (b, sw, sh) = small(px, w, (x, y, ww, hh), z);
                                    jpeg::encode(&b, sw * 4, 0, 0, sw, sh, q)
                                },
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let (a, b) = v.iter().fold((0, 0), |s, t| {
            (s.0 + t.w as usize * t.h as usize, s.1 + t.jpg.len())
        });
        if a > 0 {
            self.cost[lv] += (b as f32 / a as f32 - self.cost[lv])
                * (a as f32 / (8 * S * S) as f32).clamp(0.05, 0.6)
        }
        v
    }
}
/// 平均して 1/z に縮める
pub(crate) fn small(
    px: &[u8],
    w: usize,
    (x, y, ww, hh): (usize, usize, usize, usize),
    z: usize,
) -> (Vec<u8>, usize, usize) {
    let (sw, sh) = (ww.div_ceil(z), hh.div_ceil(z));
    let mut o = vec![0; sw * sh * 4];
    for j in 0..sh {
        for i in 0..sw {
            let mut s = [0u32; 3];
            let mut n = 0;
            for b in j * z..((j + 1) * z).min(hh) {
                for a in i * z..((i + 1) * z).min(ww) {
                    let p = ((y + b) * w + x + a) * 4;
                    for c in 0..3 {
                        s[c] += px[p + c] as u32
                    }
                    n += 1
                }
            }
            for c in 0..3 {
                o[(j * sw + i) * 4 + c] = (s[c] / n) as u8
            }
        }
    }
    (o, sw, sh)
}
