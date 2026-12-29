//! PNG の読み書きを、ほかの道具と突き合わせる:  png dec 入.png 出.rgb / png enc 幅 高さ 入.rgb 出.png
use tsunagu_net::png;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r = |p: &String| std::fs::read(p).unwrap();
    if a[0] == "dec" {
        let (w, h, p) = png::decode(&r(&a[1])).expect("開けない");
        std::fs::write(&a[2], p).unwrap();
        println!("{w} {h}")
    } else {
        let t = std::time::Instant::now();
        let v = png::encode(a[1].parse().unwrap(), a[2].parse().unwrap(), &r(&a[3]));
        println!(
            "{} バイト {:.0} ms",
            v.len(),
            t.elapsed().as_secs_f64() * 1e3
        );
        std::fs::write(&a[4], v).unwrap()
    }
}
