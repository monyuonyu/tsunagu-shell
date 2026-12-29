//! 試験用: 指定した出口で鳴っている音だけを、標準出力へ（16 ビット・左右・48000 回）。 rec 出口の名前.monitor 秒
#[cfg(target_os = "linux")]
fn main() {
    use std::io::Write;
    let a: Vec<String> = std::env::args().collect();
    let t = std::time::Instant::now();
    let s: f64 = a[2].parse().unwrap();
    assert!(a[1].ends_with(".monitor"));
    let mut o = std::io::stdout().lock();
    let end = std::sync::atomic::AtomicBool::new(false);
    tsunagu_host::pulse::record(&a[1], &end, &mut |v| {
        o.write_all(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>())
            .is_ok()
            && t.elapsed().as_secs_f64() < s
    })
    .unwrap();
}
#[cfg(not(target_os = "linux"))]
fn main() {}
