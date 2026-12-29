//! 字の出来を見る: 字のファイル 出す PPM 大きさ 文…
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = if a[1] == "-" {
        tsunagu_host::face::Face::find(false)
    } else {
        tsunagu_host::face::Face::open(a[1].as_ref())
    }
    .expect("字を読めません");
    let n: f32 = a[3].parse().unwrap();
    let t = std::time::Instant::now();
    let mut b =
        tsunagu_host::face::Board::new(900, (n * 1.6) as usize * (a.len() - 4) + 10, 0xffffff);
    for (i, s) in a[4..].iter().enumerate() {
        f.say(&mut b, 8.0, (n * 1.6).floor() * (i as f32 + 0.8), n, s, 0)
    }
    eprintln!("{:?}", t.elapsed());
    let mut o = format!("P6 {} {} 255\n", b.w, b.h).into_bytes();
    o.extend(b.px.chunks(4).flat_map(|p| [p[2], p[1], p[0]]));
    std::fs::write(&a[2], o).unwrap()
}
