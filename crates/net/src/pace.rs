//! 回線の太さと詰まり具合を見て、送ってよい量を決める
use super::*;

/// 回線の速さと遅れを、送った物が描き終わるまでの時間から見積もる
pub struct Pace {
    pub(crate) sent: std::collections::VecDeque<(u32, usize, Instant)>,
    pub(crate) top: u32,
    pub(crate) shown: u32,
    pub(crate) came: std::collections::VecDeque<(u32, Instant)>,
    pub(crate) ease: f64,
    pub(crate) lag: f64,
    pub(crate) last: Option<Instant>,
    pub rate: f64,
    pub(crate) rtt: f64,
    pub(crate) fly: usize,
    pub(crate) easy: u32,
    pub(crate) jam: u32,
    pub(crate) used: std::collections::VecDeque<(Instant, usize)>,
    pub(crate) acc: Option<(usize, Instant)>,
    /// いちばん短い往復: いまの区切りと、1 つ前の区切り
    pub(crate) low: [f64; 2],
    pub(crate) turn: Option<Instant>,
}
impl Default for Pace {
    fn default() -> Self {
        Pace {
            sent: Default::default(),
            top: 0,
            shown: 0,
            came: Default::default(),
            ease: 1.0,
            lag: 0.0,
            last: None,
            rate: 500e3,
            rtt: 1.0,
            fly: 0,
            easy: 0,
            jam: 0,
            used: Default::default(),
            acc: None,
            low: [f64::MAX; 2],
            turn: None,
        }
    }
}
impl Pace {
    /// at は、送り始めた時刻
    pub fn sent(&mut self, seq: u32, n: usize, at: Instant) {
        self.fly += n;
        self.top = seq;
        self.sent.push_back((seq, n, at))
    }
    /// 描き終わった番号
    pub fn shown(&mut self, seq: u32, at: Instant) {
        if seq == self.shown {
            return;
        }
        self.shown = seq;
        let mut t = None;
        while self
            .came
            .front()
            .is_some_and(|c| seq.wrapping_sub(c.0) as i32 >= 0)
        {
            t = self.came.pop_front()
        }
        if let Some((_, c)) = t {
            self.lag += (at.saturating_duration_since(c).as_secs_f64() - self.lag) * 0.1;
            if self.lag > 0.028 {
                self.ease = (self.ease * 0.975).max(0.1)
            } else if self.lag < 0.018 {
                self.ease = (self.ease * 1.004).min(1.0)
            }
        }
    } // 届いてから描くまでが長い端末には、量を減らす
    /// 届いた番号と時刻
    pub fn done(&mut self, seq: u32, at: Instant) {
        self.came.push_back((seq, at));
        if self.came.len() > 64 {
            self.came.pop_front();
        }
        while let Some(&(s, n, t)) = self.sent.front() {
            if seq.wrapping_sub(s) as i32 >= 0 {
                self.sent.pop_front();
                self.fly -= n;
                let took = at.saturating_duration_since(t).as_secs_f64();
                self.floor(took.max(0.0005), at);
                self.feel(n, took, at);
                let alone = self.last.is_none_or(|l| l <= t);
                let one = if alone {
                    self.acc = Some((0, at));
                    (n > 6000).then(|| {
                        n as f64
                            / (if self.last.is_none() {
                                took
                            } else {
                                took - self.rtt * 0.9
                            })
                            .max(0.0015)
                    })
                } else {
                    let a = self.acc.get_or_insert((0, self.last.unwrap_or(t)));
                    a.0 += n;
                    let d = at.saturating_duration_since(a.1).as_secs_f64();
                    if d >= 0.030 && a.0 > 6000 {
                        let r = a.0 as f64 / d;
                        *a = (0, at);
                        Some(r)
                    } else {
                        None
                    }
                }; // 続けて届いた分は 30 ミリ秒ぶんまとめて割る（まとめて届く線で、何倍にも見えないように）
                if let Some(r) = one {
                    if r > self.rate {
                        self.rate += (r - self.rate) * 0.5
                    } else if took > self.rtt + 0.2 {
                        self.rate += (r - self.rate) * 0.35
                    }
                }
                self.rate = self.rate.clamp(8e3, 200e6);
                self.last = Some(at)
            } else {
                break;
            }
        }
    }
    /// いちばん短い往復は、最近の 6〜12 秒で見る。古い値を覚え続けると、往復が延びた線を「混んでいる」と取り違えて、下げ続けてしまう（混んだときは量を減らすので、その間に本当の短さが測れる）
    fn floor(&mut self, took: f64, at: Instant) {
        let t = *self.turn.get_or_insert(at);
        if at.saturating_duration_since(t) > Duration::from_secs(6) {
            self.low = [f64::MAX, self.low[0]];
            self.turn = Some(at)
        }
        self.low[0] = self.low[0].min(took);
        self.rtt = self.low[0].min(self.low[1])
    }
    /// 小さい物ばかり送っていると、速さは直接には測れない。使っているのに遅れが増えなければ余裕があると見て少しずつ増やし、遅れが続けて増えたら減らす
    fn feel(&mut self, n: usize, took: f64, at: Instant) {
        self.used.push_back((at, n));
        while self
            .used
            .front()
            .is_some_and(|u| at.saturating_duration_since(u.0).as_secs_f64() > 0.5)
        {
            self.used.pop_front();
        }
        let busy = self.used.iter().map(|u| u.1).sum::<usize>() as f64 * 2.0 > self.rate * 0.4;
        if took < self.rtt + 0.030 {
            self.jam = 0;
            self.easy += busy as u32;
            if self.easy >= 6 {
                self.easy = 0;
                self.rate *= 1.12
            }
        } else if took > self.rtt + 0.090 {
            self.easy = 0;
            self.jam += 1;
            if self.jam >= 4 {
                self.jam = 0;
                self.rate *= 0.8
            }
        } else {
            self.easy = 0
        }
    }
    /// 次を送ってよいか（線の中に溜めない）
    pub fn free(&self) -> bool {
        let wait = self.top.wrapping_sub(self.shown) as usize;
        wait <= self.sent.len() + 1
            && (self.sent.is_empty()
                || self.sent.len() < 8
                    && (self.fly as f64) < self.rate * (self.rtt.min(0.4) + 0.012))
    }
    /// 1 枚で使ってよい量: 線で 80 ミリ秒ぶん
    pub fn room(&self) -> usize {
        (self.rate * self.ease * 0.08).clamp(4e3, 4e6) as usize
    }
    pub fn waiting(&self) -> Option<Duration> {
        self.sent.front().map(|s| s.2.elapsed())
    }
}
