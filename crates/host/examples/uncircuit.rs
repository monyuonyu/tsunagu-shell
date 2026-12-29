//! 試験用: H.264（Annex B。区切りの印 09 で 1 枚ずつ）を回路で開き、(幅, 高さ) の BGRX を並べて書く。 uncircuit 入力.h264 幅 高さ 出力.raw
#[cfg(target_os = "linux")]
fn main() {
    use std::{io::Write, time::Instant};
    let a: Vec<String> = std::env::args().collect();
    let (w, h) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    let d = std::fs::read(&a[1]).unwrap();
    let mut f = std::fs::File::create(&a[4]).unwrap();
    let at: Vec<usize> = (0..d.len().saturating_sub(5))
        .filter(|i| d[*i..*i + 5] == [0, 0, 0, 1, 9])
        .chain([d.len()])
        .collect();
    let mut c = tsunagu_host::uncircuit::Dec::new().unwrap();
    let (mut x, mut y, mut n) = (vec![], vec![], 0);
    for p in at.windows(2) {
        let t = Instant::now();
        if let Err(e) = c.one(&d[p[0]..p[1]]) {
            println!("{n} 枚目: {e}");
            std::process::exit(1)
        }
        x.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        let v = c.take(w, h).unwrap();
        y.push(t.elapsed().as_secs_f64() * 1e3);
        f.write_all(&v).unwrap();
        n += 1
    }
    let m = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    println!(
        "{n} 枚　開く {:.1} ms・取り出す {:.1} ms（中央）",
        m(&mut x),
        m(&mut y)
    )
}
#[cfg(not(target_os = "linux"))]
fn main() {}
