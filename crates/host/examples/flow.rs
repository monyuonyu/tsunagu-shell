//! 試験用: 画面の流れを 秒 だけ受け取り、枚数と、真ん中の色の移り変わりだけを出す（絵は残さない）
#[cfg(target_os = "linux")]
fn main() {
    use std::time::{Duration, Instant};
    use tsunagu_host::{flow::Flow, mutter::Room};
    let sec: f64 = std::env::args()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .unwrap_or(5.0);
    let mut r = Room::new().unwrap();
    for _ in 0..60 {
        if r.node.is_some() {
            break;
        }
        r.pump(Duration::from_millis(50)).unwrap()
    }
    let t0 = Instant::now();
    let mut f = Flow::new(r.node.expect("流れの番号が来ない")).unwrap();
    let (mut n, mut size, mut col, mut first, mut last) = (0, (0, 0, 0), vec![], 0.0, 0.0);
    while t0.elapsed().as_secs_f64() < sec {
        r.pump(Duration::ZERO).unwrap();
        let r = f.next(Duration::from_millis(100), &mut |w, h, st, d| {
            n += 1;
            size = (w, h, st);
            let i = h / 2 * st + w / 2 * 4;
            let c = [d[i + 2], d[i + 1], d[i]];
            if col.last() != Some(&c) {
                col.push(c)
            }
            last = t0.elapsed().as_secs_f64();
            if n == 1 {
                first = last
            }
        });
        if let Err(e) = r {
            println!("だめ {e}");
            break;
        }
    }
    println!(
        "最初の絵 {:.0} ms・{n} 枚・毎秒 {:.0}・{size:?}・真ん中の色 {:?}",
        first * 1e3,
        (n as f64 - 1.0) / (last - first).max(0.001),
        &col[..col.len().min(8)]
    )
}
#[cfg(not(target_os = "linux"))]
fn main() {}
