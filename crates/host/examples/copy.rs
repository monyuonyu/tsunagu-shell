//! にせの机（test/lin_mock.py）を相手に、コピーと貼り付けを試す: copy … コピーのたびに新しい中身が来るか　slow … 貼り付ける相手が遅くても、操作が止まらないか
use std::{
    thread::sleep,
    time::{Duration, Instant},
};
use tsunagu_host::trial::*;
use tsunagu_net::In;
fn s(g: Got) -> String {
    match g {
        Got::Text(t) => t,
        Got::Same => "変わっていない".into(),
        Got::No => "なし".into(),
        _ => "ほか".into(),
    }
}
fn ms(n: u64) {
    sleep(Duration::from_millis(n))
}
fn main() {
    let m = std::env::args().nth(1).expect("copy か slow");
    let _k = Screen::new(Default::default());
    let mut h = Held::default();
    ms(1000);
    // 見る側と同じ順: 先に「変わったら教えて」と頼み、そのあと Ctrl＋C
    let copy = |h: &mut Held| {
        let t = std::thread::spawn(|| clip_take(true));
        ms(20);
        h.apply(In::Key(17, true));
        h.apply(In::Key(67, true));
        h.apply(In::Key(67, false));
        h.apply(In::Key(17, false));
        s(t.join().unwrap())
    };
    if m == "copy" {
        println!("1回目={}", copy(&mut h));
        ms(600);
        println!("2回目={}", copy(&mut h));
        ms(400);
        println!("入れる={}", clip_text("端末の字"));
        ms(300);
        println!("入れた後={}", copy(&mut h));
        println!("いまの物={}", s(clip_take(false)))
    } else {
        println!("入れる={}", clip_text(&"x".repeat(200_000)));
        ms(600);
        let t = Instant::now();
        println!("動かす");
        h.apply(In::Move(10, 20));
        while t.elapsed().as_secs() < 2 {
            ms(50)
        }
    }
}
