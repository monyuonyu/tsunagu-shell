//! 比べる用: jpg 入力.jpg → 標準出力へ BGRX。 jpg - 幅 高さ 画質 入力.bgrx → JPEG。 jpg -t 入力.jpg は速さ
use std::io::Write;
use tsunagu_net::jpeg;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let o = match &a[0][..] {
        "-" => {
            let (w, h) = (
                a[1].parse::<usize>().unwrap(),
                a[2].parse::<usize>().unwrap(),
            );
            jpeg::encode(
                &std::fs::read(&a[4]).unwrap(),
                w * 4,
                0,
                0,
                w,
                h,
                a[3].parse().unwrap(),
            )
        }
        "-t" => {
            let d = std::fs::read(&a[1]).unwrap();
            let t = std::time::Instant::now();
            for _ in 0..20 {
                std::hint::black_box(jpeg::decode(&d));
            }
            println!("{:.1} ms/枚", t.elapsed().as_secs_f64() * 50.0);
            return;
        }
        f => jpeg::decode(&std::fs::read(f).unwrap()).unwrap().2,
    };
    std::io::stdout().write_all(&o).unwrap()
}
