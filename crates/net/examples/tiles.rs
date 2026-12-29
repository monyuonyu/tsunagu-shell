//! 今の送り方（変わったマスだけ JPEG）で、どれだけの量と時間になるか:  tiles 幅 高さ 画質 < BGRX の絵の列 [出す場所（復元の確認用に、枚ごとの量）]
use std::io::Read;
use tsunagu_net::*;
fn main() {
    let a: Vec<usize> = std::env::args()
        .skip(1)
        .take(3)
        .map(|x| x.parse().unwrap())
        .collect();
    let (w, h) = (a[0], a[1]);
    let mut d = Differ::new(w, h);
    let mut b = vec![0; w * h * 4];
    let (mut n, mut sum, mut t, mut first) = (0, 0, 0.0, 0);
    let mut i = std::io::stdin().lock();
    while i.read_exact(&mut b).is_ok() {
        let t0 = std::time::Instant::now();
        let m = if std::env::var_os("SHIFT").is_some() {
            d.shift(&b)
        } else {
            vec![]
        };
        let k = frame2(0, &m, &d.step(&b, a[2] as u8)).len();
        if n == 0 {
            first = k
        } else {
            sum += k;
            t += t0.elapsed().as_secs_f64()
        }
        n += 1
    }
    println!(
        "最初 {} KB　あと 1 枚 {:.1} KB（30 枚/秒なら {:.1} Mbps）　{:.1} ms/枚",
        first / 1000,
        sum as f64 / 1e3 / (n - 1) as f64,
        sum as f64 * 8.0 * 30.0 / 1e6 / (n - 1) as f64,
        t * 1e3 / (n - 1) as f64
    )
}
