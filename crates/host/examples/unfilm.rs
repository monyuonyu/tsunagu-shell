//! 試験用（Windows）: 動画（Annex B。区切りの印 09 で 1 枚ずつ）を回路で開き、最後の 1 枚の BGRX を書く。 unfilm h264|hevc 入力 幅 高さ 出力.raw
#[cfg(windows)]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (w, h) = (
        a[3].parse::<usize>().unwrap(),
        a[4].parse::<usize>().unwrap(),
    );
    let d = std::fs::read(&a[2]).unwrap();
    let hv = a[1] == "hevc";
    let at: Vec<usize> = (0..d.len().saturating_sub(5))
        .filter(|i| d[*i..*i + 4] == [0, 0, 0, 1] && d[*i + 4] == if hv { 0x46 } else { 9 })
        .chain([d.len()])
        .collect();
    let mut c = tsunagu_host::unfilm::Dec::new(hv, (w, h)).unwrap();
    let (mut ms, mut n, mut last) = (vec![], 0, vec![]);
    for p in at.windows(2) {
        let t = std::time::Instant::now();
        match c.one(&d[p[0]..p[1]], |s, row| {
            last.clear();
            for y in 0..h {
                last.extend_from_slice(unsafe { std::slice::from_raw_parts(s.add(y * row), w * 4) })
            }
        }) {
            Ok(y) => n += y as u32,
            Err(e) => {
                println!("だめ: {e}");
                return;
            }
        }
        ms.push(t.elapsed().as_secs_f64() * 1e3)
    }
    ms.sort_by(f64::total_cmp);
    println!(
        "{} 枚入れて {n} 枚出た　1 枚 {:.1} ms",
        at.len() - 1,
        ms[ms.len() / 2]
    );
    std::fs::write(&a[5], &last).unwrap()
}
#[cfg(not(windows))]
fn main() {}
