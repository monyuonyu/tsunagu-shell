//! 1 つのプログラムのまま動かすとき（Linux）の、目と手とお知らせ
pub use crate::os::{confirm, notice, status};
use tsunagu_net::In;
pub type Eye = crate::Look;
pub struct Hand(crate::os::Held);
impl Hand {
    pub fn apply(&mut self, _: &[u8], i: In) {
        self.0.apply(i)
    }
}
pub struct Desk(std::sync::mpsc::SyncSender<In>);
impl Desk {
    pub fn ask(&self, _: &[u8], i: In) {
        let _ = self.0.send(i);
    }
}
pub fn open(say: std::sync::mpsc::Sender<Vec<u8>>) -> (crate::Look, Hand, Desk) {
    let (s, r) = std::sync::mpsc::sync_channel(64);
    let s2 = say.clone();
    let spot = std::sync::Arc::new(crate::Spot::default());
    std::thread::spawn(move || crate::desk::work(r, |m| say.send(m).is_ok()));
    (
        crate::Look::new(move |m| s2.send(m).is_ok(), spot.clone()),
        Hand(crate::os::Held::with(spot)),
        Desk(s),
    )
}
