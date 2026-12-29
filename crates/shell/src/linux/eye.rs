//! 相手の画面の写し。届いた四角（JPEG）と「ずらし」を重ね、窓の大きさに合わせて切り出す。窓の作りには関わらない
use tsunagu_net::jpeg;
pub type Tile = (i32, i32, i32, i32, Vec<u8>);
/// 左・元の上・先の上・幅・高さ
pub type Move = [u16; 5];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    px: Vec<u8>,
}
impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        Canvas {
            w,
            h,
            px: vec![0; w * h * 4],
        }
    }
    /// 全部を入れ替える（同じ大きさのときだけ）
    pub fn fill(&mut self, v: Vec<u8>) {
        if v.len() == self.px.len() {
            self.px = v
        }
    }
    /// 絵の中の四角を、縦にずらして写す（重なってもよい）
    pub fn shift(&mut self, m: Move) -> Option<Rect> {
        let [x, from, to, w, h] = m.map(|v| v as usize);
        if w == 0 || h == 0 || x + w > self.w || from.max(to) + h > self.h {
            return None;
        }
        let s = self.w * 4;
        let mut go = |i: usize| {
            let a = (from + i) * s + x * 4;
            self.px.copy_within(a..a + w * 4, (to + i) * s + x * 4)
        };
        if to > from {
            (0..h).rev().for_each(&mut go)
        } else {
            (0..h).for_each(&mut go)
        }
        Some(Rect { x, y: to, w, h })
    }
    /// ほどいた四角を置く。粗く送られて来た物（中身が小さい）は、なめらかに伸ばす
    pub fn put(&mut self, t: &Tile, (iw, ih, d): &(usize, usize, Vec<u8>)) -> Option<Rect> {
        let [x, y, w, h] = [t.0, t.1, t.2, t.3].map(|v| v.max(0) as usize);
        if w == 0 || h == 0 || x + w > self.w || y + h > self.h {
            return None;
        }
        let s = self.w * 4;
        if (*iw, *ih) == (w, h) {
            for j in 0..h {
                self.px[(y + j) * s + x * 4..][..w * 4].copy_from_slice(&d[j * w * 4..][..w * 4])
            }
        } else {
            scale(
                d,
                *iw,
                *ih,
                (w, h),
                Rect { x: 0, y: 0, w, h },
                &mut |j, r| self.px[(y + j) * s + x * 4..][..w * 4].copy_from_slice(r),
            )
        }
        Some(Rect { x, y, w, h })
    }
    /// (ow, oh) に合わせたときの、四角 r の中身
    pub fn cut(&self, out: (usize, usize), r: Rect) -> Vec<u8> {
        let mut o = Vec::with_capacity(r.w * r.h * 4);
        if out == (self.w, self.h) {
            for j in r.y..r.y + r.h {
                o.extend_from_slice(&self.px[(j * self.w + r.x) * 4..][..r.w * 4])
            }
        } else {
            scale(&self.px, self.w, self.h, out, r, &mut |_, l| {
                o.extend_from_slice(l)
            })
        }
        o
    }
    /// 絵の四角 r が、(ow, oh) に合わせたときにどこになるか（にじみの分だけ広め）
    pub fn seen(&self, (ow, oh): (usize, usize), r: Rect) -> Rect {
        if (ow, oh) == (self.w, self.h) {
            return r;
        }
        let f = |a: usize, n: usize, o: usize, m: usize| {
            let k = 1 + o / m.max(1);
            let (p, q) = ((a * o / m).saturating_sub(k), ((a + n) * o).div_ceil(m) + k);
            (p, q.min(o) - p.min(q.min(o)))
        };
        let ((x, w), (y, h)) = (f(r.x, r.w, ow, self.w), f(r.y, r.h, oh, self.h));
        Rect { x, y, w, h }
    }
}
/// 四角をほどく。多いときは手分けする
pub fn open(t: &[Tile]) -> Vec<Option<(usize, usize, Vec<u8>)>> {
    let n = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4);
    if t.iter().map(|t| t.4.len()).sum::<usize>() < 60_000 || n == 1 {
        return t.iter().map(|t| jpeg::decode(&t.4)).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut o: Vec<_> = t.iter().map(|_| None).collect();
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..n)
            .map(|_| {
                s.spawn(|| {
                    let mut v = vec![];
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(t) = t.get(i) else { return v };
                        v.push((i, jpeg::decode(&t.4)))
                    }
                })
            })
            .collect();
        for h in hs {
            for (i, d) in h.join().unwrap_or_default() {
                o[i] = d
            }
        }
    });
    o
}
/// (w, h) の絵を (ow, oh) に伸び縮みさせ、そのうち r の分を 1 行ずつ渡す。間は直線でならす
fn scale(
    px: &[u8],
    w: usize,
    h: usize,
    (ow, oh): (usize, usize),
    r: Rect,
    out: &mut dyn FnMut(usize, &[u8]),
) {
    let at = |i: usize, o: usize, n: usize| {
        let p = (((2 * i + 1) * n * 128) / o) as i64 - 128;
        let p = p.clamp(0, (n as i64 - 1) * 256) as usize;
        (p >> 8, ((p >> 8) + 1).min(n - 1), (p & 255) as u32)
    };
    let xs: Vec<_> = (r.x..r.x + r.w).map(|i| at(i, ow, w)).collect();
    let mut l = vec![255u8; r.w * 4];
    for j in 0..r.h {
        let (y0, y1, fy) = at(r.y + j, oh, h);
        let (a, b) = (&px[y0 * w * 4..][..w * 4], &px[y1 * w * 4..][..w * 4]);
        for (o, &(x0, x1, fx)) in l.chunks_exact_mut(4).zip(&xs) {
            for c in 0..3 {
                let p = a[x0 * 4 + c] as u32 * (256 - fx) + a[x1 * 4 + c] as u32 * fx;
                let q = b[x0 * 4 + c] as u32 * (256 - fx) + b[x1 * 4 + c] as u32 * fx;
                o[c] = ((p * (256 - fy) + q * fy + 32768) >> 16) as u8
            }
        }
        out(j, &l)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parts_match_the_whole() {
        let (w, h) = (97, 61);
        let mut c = Canvas::new(w, h);
        for (i, p) in c.px.iter_mut().enumerate() {
            *p = (i * 7919 >> 3) as u8
        }
        for o in [(97, 61), (50, 31), (140, 88), (1, 1)] {
            let all = c.cut(
                o,
                Rect {
                    x: 0,
                    y: 0,
                    w: o.0,
                    h: o.1,
                },
            );
            let r = Rect {
                x: o.0 / 3,
                y: o.1 / 4,
                w: (o.0 / 2).max(1),
                h: (o.1 / 2).max(1),
            };
            let part = c.cut(o, r);
            for j in 0..r.h {
                assert_eq!(
                    part[j * r.w * 4..][..r.w * 4],
                    all[((r.y + j) * o.0 + r.x) * 4..][..r.w * 4]
                )
            }
        }
    }
    #[test]
    fn dirty_covers_change() {
        let (w, h) = (200, 120);
        for o in [(200, 120), (133, 80), (77, 46), (311, 187)] {
            for r in [
                Rect {
                    x: 0,
                    y: 0,
                    w: 1,
                    h: 1,
                },
                Rect {
                    x: 199,
                    y: 119,
                    w: 1,
                    h: 1,
                },
                Rect {
                    x: 50,
                    y: 33,
                    w: 40,
                    h: 7,
                },
            ] {
                let mut c = Canvas::new(w, h);
                let full = Rect {
                    x: 0,
                    y: 0,
                    w: o.0,
                    h: o.1,
                };
                let a = c.cut(o, full);
                for j in 0..r.h {
                    c.px[((r.y + j) * w + r.x) * 4..][..r.w * 4].fill(255)
                }
                let b = c.cut(o, full);
                let s = c.seen(o, r);
                assert!(s.x + s.w <= o.0 && s.y + s.h <= o.1);
                for y in 0..o.1 {
                    for x in 0..o.0 {
                        let i = (y * o.0 + x) * 4;
                        if a[i..i + 3] != b[i..i + 3] {
                            assert!(
                                x >= s.x && x < s.x + s.w && y >= s.y && y < s.y + s.h,
                                "{o:?} {r:?} {s:?} {x},{y}"
                            )
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn shifting_overlaps() {
        for (f, t) in [(2, 5), (5, 2)] {
            let mut c = Canvas::new(4, 20);
            for (i, p) in c.px.iter_mut().enumerate() {
                *p = (i / 16) as u8
            }
            c.shift([0, f, t, 4, 10]);
            for i in 0..10usize {
                assert_eq!(c.px[(t as usize + i) * 16], f as u8 + i as u8)
            }
        }
        assert!(Canvas::new(4, 4).shift([0, 0, 1, 4, 4]).is_none())
    }
}
