//! 自作 JPEG の速さと、中身の指紋（前後で同じ絵になるか）。 jpg_speed 絵の列.raw 幅 高さ
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (w, h) = (
        a[2].parse::<usize>().unwrap(),
        a[3].parse::<usize>().unwrap(),
    );
    use std::io::Read;
    let mut f = std::fs::File::open(&a[1]).unwrap();
    let mut p = vec![0; w * h * 4];
    let (mut ms, mut sum, mut n, mut bytes) = (vec![], 0u64, 0, 0);
    while n < 12 && f.read_exact(&mut p).is_ok() {
        for q in [75, 40] {
            let t = std::time::Instant::now();
            let j = tsunagu_net::jpeg::encode(&p, w * 4, 0, 0, w, h, q);
            ms.push(t.elapsed().as_secs_f64() * 1e3);
            bytes += j.len();
            for b in j {
                sum = (sum ^ b as u64).wrapping_mul(0x100000001b3)
            }
        }
        n += 1
    }
    ms.sort_by(f64::total_cmp);
    println!(
        "中央 {:.1} ms/枚（1 本の糸）　合計 {bytes} バイト　指紋 {sum:016x}",
        ms[ms.len() / 2]
    )
}
