//! 操作（マウス・キー・文字）
use super::*;

/// GNOME は、矢印を絵に入れてもらう
pub struct Pointer;
impl Pointer {
    pub const HAVE: bool = false;
    pub fn new(_: Arc<Spot>) -> Self {
        Pointer
    }
    pub fn poll(&mut self) -> Vec<Vec<u8>> {
        vec![]
    }
}
#[derive(Default)]
pub struct Held {
    k: Vec<u16>,
    b: [bool; 3],
    spot: Arc<Spot>,
}
impl Held {
    fn say(&self, d: Do) {
        say_to(self.spot.desk.load(SeqCst), d)
    }
    pub fn with(spot: Arc<Spot>) -> Self {
        let mut h = Held::default();
        h.spot = spot;
        h
    }
    pub fn apply(&mut self, i: In) {
        match i {
            In::Move(x, y) => self.say(Do::Point(x, y)),
            In::Nudge(x, y) => self.say(Do::Nudge(x, y)),
            In::Button(b, d) => {
                let n = b as usize;
                if n < 3 && d != self.b[n] {
                    self.b[n] = d;
                    self.say(Do::Button(b, d))
                }
            }
            In::Wheel(x, y) => self.say(Do::Wheel(x, y)),
            In::Key(k, d) => {
                let n = self.k.len();
                self.k.retain(|x| *x != k);
                let was = n != self.k.len();
                if d {
                    self.k.push(k)
                }
                if d != was && self.k.len() < 20 {
                    self.say(Do::Key(k, d))
                }
            }
            In::Text(s) => self.say(Do::Text(s)),
            In::Free => *self = Held::with(self.spot.clone()),
            In::Pick(k) => self.spot.want.store(k, SeqCst),
            _ => (),
        }
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        for k in &self.k {
            self.say(Do::Key(*k, false))
        }
        for n in 0..3 {
            if self.b[n] {
                self.say(Do::Button(n as u8, false))
            }
        }
    }
}
