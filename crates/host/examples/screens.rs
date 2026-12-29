//! 画面が何枚かある机で、一覧・選び替え・指す場所を試す（test/lin_screens_test.py から使う）。pick 番号 / move x y / click x y / see（いまの一覧・大きさ・それぞれの画面の、左上から 8 分の 1 の所の色）/ film（回路で動画にして、枚数と大きさ）
use std::{
    io::BufRead,
    sync::{atomic::Ordering::SeqCst, Arc},
    time::{Duration, Instant},
};
use tsunagu_host::trial::*;
use tsunagu_net::*;
fn main() {
    init();
    let draw = std::env::var_os("TSU_BARE").is_none(); // TSU_BARE: 矢印を描き込まない（Windows では DXGI の道）
    let spot = Arc::new(Spot::default());
    let mut s = Screen::new(spot.clone());
    let mut h = Held::with(spot.clone());
    let settle = move |s: &mut Screen, spot: &Spot, ms: u64| {
        let t = Instant::now();
        let mut last = None;
        while t.elapsed() < Duration::from_millis(ms) {
            let k = spot.want.swap(KEEP, SeqCst);
            if k != KEEP {
                s.choose(k);
            }
            if let Some((w, h, _)) = s.peek(draw, 20) {
                last = Some((w, h))
            } else {
                last = None
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        last
    };
    for l in std::io::stdin().lock().lines().map_while(Result::ok) {
        let a: Vec<&str> = l.split_whitespace().collect();
        let n = |i: usize| a.get(i).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        match a.first().copied() {
            Some("pick") => {
                h.apply(In::Pick(n(1) as u8));
                println!("ok")
            }
            Some("move") => {
                h.apply(In::Move(n(1) as u16, n(2) as u16));
                println!("ok")
            }
            Some("click") => {
                h.apply(In::Move(n(1) as u16, n(2) as u16));
                h.apply(In::Button(0, true));
                h.apply(In::Button(0, false));
                println!("ok")
            }
            Some("see") => {
                let size = settle(&mut s, &spot, n(1).max(250) as u64);
                let (now, l) = s.screens();
                let (x0, y0, _, _) = if now == ALL {
                    bounds(&l)
                } else {
                    l.get(now as usize)
                        .map_or((0, 0, 0, 0), |p| (p.x, p.y, p.w, p.h))
                };
                let mut c = vec![];
                if let Some((w, hh)) = size {
                    let px = s.pixels().map(|p| p.to_vec()).unwrap_or_default();
                    for (i, p) in l.iter().enumerate() {
                        if now != ALL && now as usize != i {
                            continue;
                        }
                        let (bw, bh) = if now == ALL {
                            let b = bounds(&l);
                            (b.2, b.3)
                        } else {
                            (p.w, p.h)
                        };
                        let (x, y) = (
                            ((p.x - x0) as usize + p.w as usize / 8) * w / bw as usize,
                            ((p.y - y0) as usize + p.h as usize / 8) * hh / bh as usize,
                        );
                        if let Some(q) = px.get((y * w + x) * 4..(y * w + x) * 4 + 3) {
                            c.push(format!("{i}:{},{},{}", q[2], q[1], q[0]))
                        }
                    }
                }
                println!(
                    "now={now} size={size:?} panes={} at={:?} color={} why={:?}",
                    l.iter()
                        .map(|p| format!(
                            "{},{},{}x{}{}",
                            p.x,
                            p.y,
                            p.w,
                            p.h,
                            if p.main { "*" } else { "" }
                        ))
                        .collect::<Vec<_>>()
                        .join(" "),
                    spot.at(),
                    c.join(" "),
                    s.why()
                )
            }
            Some("shot") => {
                settle(&mut s, &spot, 300);
                let (w, h) = settle(&mut s, &spot, 100).unwrap_or((0, 0));
                let p: Vec<u8> = s
                    .pixels()
                    .unwrap_or_default()
                    .chunks(4)
                    .flat_map(|q| [q[2], q[1], q[0]])
                    .collect();
                let _ = std::fs::write(a[1], png::encode(w, h, &p));
                println!("ok")
            }
            Some("film") => {
                let size = settle(&mut s, &spot, 600);
                let k = s.films();
                let Some((w, h2)) = size.filter(|_| k != 0) else {
                    println!("回路なし");
                    continue;
                };
                s.film_start(CAN_H264, (w, h2, 60), 8_000_000);
                let (mut c, mut b, t) = (0, 0, Instant::now());
                while t.elapsed().as_millis() < 1500 {
                    s.peek(draw, 12);
                    if s.film_ready() {
                        if let Some((d, _, _)) = s.film(8_000_000, c == 0) {
                            if !d.is_empty() {
                                c += 1;
                                b += d.len()
                            }
                        }
                    } else {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                }
                s.film_stop();
                println!("枚数={c} 量={b} {w}x{h2}")
            }
            _ => {}
        }
    }
}
