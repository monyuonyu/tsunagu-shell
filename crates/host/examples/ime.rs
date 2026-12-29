//! 試験用: 標準入力の 1 行を、そのまま文字として入れる。「!key 番号」はキー、「!wait 秒」は待つ
#[cfg(target_os = "linux")]
fn main() {
    use std::{
        io::BufRead,
        time::{Duration, Instant},
    };
    use tsunagu_host::{ime, mutter::Room};
    let mut r = Room::new().unwrap();
    let mut i = ime::Ime::new().unwrap();
    eprintln!("いまの入力 {}", i.was());
    for l in std::io::stdin().lock().lines().map_while(Result::ok) {
        if let Some(k) = l.strip_prefix("!key ") {
            let k = k.parse().unwrap();
            i.pump(Duration::from_millis(80)).unwrap();
            r.key(k, true);
            r.key(k, false);
            i.pump(Duration::from_millis(80)).unwrap()
        } else if let Some(t) = l.strip_prefix("!wait ") {
            let t = Duration::from_secs_f64(t.parse().unwrap());
            let e = Instant::now() + t;
            while Instant::now() < e {
                i.pump(Duration::from_millis(50)).unwrap();
                r.pump(Duration::ZERO).unwrap()
            }
        } else {
            let t = Instant::now();
            let ok = i.put(&l).unwrap();
            println!("{ok} {:.0} ms", t.elapsed().as_secs_f64() * 1e3)
        }
    }
    drop(i);
    ime::settle()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
