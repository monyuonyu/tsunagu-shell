//! 試験用: BGRX の絵の列を回路で圧縮する。 circuit 入力.raw 幅 高さ 出す幅 出す高さ qp 出力.h264
#[cfg(target_os = "linux")]
fn main() {
    use std::{
        io::{Read, Write},
        time::Instant,
    };
    let a: Vec<String> = std::env::args().collect();
    let n = |i: usize| a[i].parse::<usize>().unwrap();
    let (sw, sh, w, h, qp) = (n(2), n(3), n(4), n(5), n(6) as u32);
    let mut f = std::fs::File::open(&a[1]).unwrap();
    let mut o = std::fs::File::create(&a[7]).unwrap();
    let t = Instant::now();
    let mut e = tsunagu_host::circuit::Any::new(w, h).unwrap();
    let mut s = vec![];
    let ready = t.elapsed();
    let mut p = vec![0; sw * sh * 4];
    let (mut ms, mut b, mut k) = (vec![], 0, 0);
    while k < 90 && f.read_exact(&mut p).is_ok() {
        let t = Instant::now();
        tsunagu_host::circuit::split(&p, sw * 4, (sw, sh), (w, h), &mut s);
        e.load_split(&s).unwrap();
        let v = e.go(qp + (k as u32 % 3), k == 40).unwrap();
        ms.push(t.elapsed().as_secs_f64() * 1e3);
        b += v.len();
        o.write_all(&v).unwrap();
        k += 1
    }
    ms.sort_by(f64::total_cmp);
    println!(
        "用意 {:.0} ms　{k} 枚　1 枚 中央 {:.1}・最大 {:.1} ms　毎秒 60 枚なら {:.1} Mbps",
        ready.as_secs_f64() * 1e3,
        ms[ms.len() / 2],
        ms[ms.len() - 1],
        b as f64 / k as f64 * 8.0 * 60.0 / 1e6
    )
}
#[cfg(not(target_os = "linux"))]
fn main() {}
