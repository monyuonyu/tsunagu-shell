//! QR の確かめ用: 引数の文を PBM で出す
#[path = "../src/qr.rs"]
mod qr;
fn main() {
    let m = qr::make(std::env::args().nth(1).unwrap().as_bytes()).expect("長すぎ");
    let n = m.len();
    let s = 6;
    println!("P1\n{0} {0}", (n + 8) * s);
    for y in 0..(n + 8) * s {
        let r: Vec<&str> = (0..(n + 8) * s)
            .map(|x| {
                let (a, b) = ((y / s).wrapping_sub(4), (x / s).wrapping_sub(4));
                if a < n && b < n && m[a][b] {
                    "1"
                } else {
                    "0"
                }
            })
            .collect();
        println!("{}", r.join(" "))
    }
}
