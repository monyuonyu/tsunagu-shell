//! 音の縮め方（自作）。48000 回・左右 2 つの 16 ビットを、1 つ 4 ビットに。前の音からの差を、差の大きさに合わせて伸び縮みする物差しで測る（ADPCM の考え方）。約 390 kbps
//! 1 通は 20 ミリ秒（960 組）で、始めの値も入れてある＝途中の 1 通が無くても次から正しく鳴る: 左の値 i16・左の物差し u8・0・右も同じ・（左 | 右 << 4）× 960
pub const N: usize = 960;
pub const LEN: usize = 8 + N;
/// 物差し。1 割ずつ大きくなる
fn steps() -> &'static [i32] {
    static S: std::sync::OnceLock<Vec<i32>> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let mut v = vec![7];
        while *v.last().unwrap() < 30_000 {
            let s = v[v.len() - 1];
            v.push(s + s / 10 + 1)
        }
        v
    })
}
#[derive(Clone, Copy, Default)]
struct Side {
    at: i32,
    k: usize,
}
impl Side {
    fn step(&mut self, n: u8) -> i16 {
        let t = steps();
        let s = t[self.k];
        let mut d = s >> 3;
        if n & 1 != 0 {
            d += s >> 2
        }
        if n & 2 != 0 {
            d += s >> 1
        }
        if n & 4 != 0 {
            d += s
        }
        self.at = (self.at + if n & 8 != 0 { -d } else { d }).clamp(-32768, 32767);
        self.k = (self.k as i32 + [-1, -1, -1, -1, 2, 4, 6, 8][n as usize & 7])
            .clamp(0, t.len() as i32 - 1) as usize;
        self.at as i16
    }
    fn put(&mut self, v: i16) -> u8 {
        let s = steps()[self.k];
        let mut d = v as i32 - self.at;
        let mut n = 0;
        if d < 0 {
            n = 8;
            d = -d
        }
        for (b, q) in [(4, s), (2, s >> 1), (1, s >> 2)] {
            if d >= q {
                n |= b;
                d -= q
            }
        }
        self.step(n);
        n
    }
}
#[derive(Default)]
pub struct Wave {
    b: Vec<i16>,
    s: [Side; 2],
}
impl Wave {
    /// 左右の順の音をためて、20 ミリ秒ごとに 1 通にして渡す。out が偽を返したら止める
    pub fn put(&mut self, d: &[i16], out: &mut dyn FnMut(Vec<u8>) -> bool) -> bool {
        self.b.extend_from_slice(d);
        let mut i = 0;
        while self.b.len() - i >= N * 2 {
            let mut o = Vec::with_capacity(LEN);
            for s in &self.s {
                o.extend_from_slice(&(s.at as i16).to_le_bytes());
                o.extend_from_slice(&[s.k as u8, 0])
            }
            for p in self.b[i..i + N * 2].chunks_exact(2) {
                o.push(self.s[0].put(p[0]) | self.s[1].put(p[1]) << 4)
            }
            i += N * 2;
            if !out(o) {
                return false;
            }
        }
        self.b.drain(..i);
        true
    }
}
pub fn open(d: &[u8]) -> Option<Vec<i16>> {
    if d.len() != LEN {
        return None;
    }
    let f = |i: usize| Side {
        at: i16::from_le_bytes([d[i], d[i + 1]]) as i32,
        k: (d[i + 2] as usize).min(steps().len() - 1),
    };
    let (mut l, mut r) = (f(0), f(4));
    Some(
        d[8..]
            .iter()
            .flat_map(|b| [l.step(b & 15), r.step(b >> 4)])
            .collect(),
    )
}
/// 鳴らす側が、どれだけ溜めておくか。届き方にむらがあって途切れたら多めに（最大 0.16 秒）、30 秒途切れなければ少しずつ減らす。数は組（48000 で 1 秒）
pub struct Pool {
    pub want: usize,
    low: usize,
    n: usize,
    calm: usize,
    fresh: bool,
}
impl Default for Pool {
    fn default() -> Pool {
        Pool {
            want: 1920,
            low: usize::MAX,
            n: 0,
            calm: 0,
            fresh: true,
        }
    }
}
impl Pool {
    /// 1 通（len 組）届いた。まだ鳴っていないのは held 組。rest は、前の 1 通からしばらく間があったか（送る側は、無音のあいだ何も送らない。回線の途切れとは数えない）。返すのは、先に足す無音の長さ。None なら、その 1 通は捨てる
    pub fn come(&mut self, held: usize, len: usize, rest: bool) -> Option<usize> {
        if held == 0 {
            if !self.fresh && !rest {
                self.want = (self.want + 1440).min(7680)
            }
            (self.fresh, self.low, self.n, self.calm) = (false, usize::MAX, 0, 0);
            return Some(self.want);
        }
        if held > self.want + 7200 {
            return None;
        }
        self.low = self.low.min(held);
        self.n += len;
        self.calm += len;
        if self.calm >= 48000 * 30 {
            self.calm = 0;
            self.want = self.want.saturating_sub(480).max(1920)
        }
        if self.n >= 48000 * 2 {
            let much = self.low > self.want + len;
            (self.low, self.n) = (usize::MAX, 0);
            if much {
                return None;
            }
        }
        Some(0)
    }
} // 2 秒のあいだ、ずっと余っていたら 1 通捨てて追いつく
#[cfg(test)]
mod tests {
    use super::*;
    /// むらのある届き方を作り、途切れた回数・捨てた数・溜まり（最後の平均、組）を数える
    fn play(late: impl Fn(usize) -> f64, sec: usize) -> (usize, usize, f64) {
        let mut p = Pool::default();
        let (mut end, mut last, mut gap, mut lost, mut sum, mut k) = (0f64, 0f64, 0, 0, 0f64, 0);
        for i in 0..sec * 50 {
            let t = (i as f64 * 0.02 + late(i)).max(last);
            last = t;
            let held = ((end - t).max(0.0) * 48000.0) as usize;
            match p.come(held, N, false) {
                None => lost += 1,
                Some(s) => {
                    if held == 0 {
                        gap += 1;
                        end = t
                    }
                    end += (s + N) as f64 / 48000.0
                }
            }
            if i >= sec * 40 {
                sum += held as f64;
                k += 1
            }
        }
        (gap - 1, lost, sum / k as f64)
    }
    #[test]
    fn pool_rides_over_bumps() {
        assert_eq!(play(|_| 0.0, 60).0, 0);
        let mut worst = vec![];
        for (ms, every) in [(60, 25), (120, 40), (150, 97)] {
            let (gap, lost, held) = play(
                |i| {
                    if i % every == every - 1 {
                        ms as f64 / 1000.0
                    } else {
                        0.0
                    }
                },
                60,
            );
            worst.push((ms, gap, lost, held));
            assert!(gap <= 4 && lost <= 12 && held < 15000.0, "{worst:?}")
        }
        let (_, _, held) = play(|i| if i == 100 { 0.4 } else { 0.0 }, 120);
        assert!(
            held < 6000.0,
            "一度の大きな遅れのあと、溜まったまま: {held}"
        )
    }
    #[test]
    fn silence_is_not_a_gap() {
        let mut p = Pool::default();
        for _ in 0..9 {
            assert_eq!(p.come(0, N, true), Some(1920));
            for _ in 0..50 {
                assert_eq!(p.come(1920, N, false), Some(0))
            }
        }
        assert_eq!(p.come(0, N, false), Some(3360))
    }
    #[test]
    fn close_to_the_original() {
        for (hz, amp, want) in [
            (440.0, 12000.0, 35.0),
            (3000.0, 9000.0, 20.0),
            (100.0, 300.0, 20.0),
        ] {
            let v: Vec<i16> = (0..48000)
                .flat_map(|i| {
                    let t = i as f64 / 48000.0 * std::f64::consts::TAU;
                    [
                        ((t * hz).sin() * amp) as i16,
                        ((t * hz * 1.5).cos() * amp * 0.7) as i16,
                    ]
                })
                .collect();
            let mut w = Wave::default();
            let mut o = vec![];
            for c in v.chunks(1234) {
                w.put(c, &mut |p| {
                    o.extend(open(&p).unwrap());
                    true
                });
            }
            assert_eq!(o.len(), 96000);
            let (s, n) = v.iter().zip(&o).skip(2000).fold((0f64, 0f64), |a, (x, y)| {
                (
                    a.0 + (*x as f64).powi(2),
                    a.1 + (*x as f64 - *y as f64).powi(2),
                )
            });
            let db = 10.0 * (s / n.max(1.0)).log10();
            assert!(db > want, "{hz} {db}")
        }
        assert!(open(&[0; 5]).is_none());
        assert!(open(&[255; LEN]).is_some())
    }
    /// ページ（app.js）と同じ物差しか
    #[test]
    fn ruler() {
        assert_eq!(
            (steps().len(), steps()[10], *steps().last().unwrap()),
            (84, 26, 32894)
        )
    }
}
