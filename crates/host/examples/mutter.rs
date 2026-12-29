//! 試験用（test/lin_mutter_test.py から）: 標準入力の 1 行 1 つの頼みを GNOME に渡す。答えは 1 行
#[cfg(target_os = "linux")]
fn main() {
    use std::{io::BufRead, time::Duration};
    use tsunagu_host::mutter::*;
    let mut r = Room::new().unwrap();
    for _ in 0..40 {
        if r.node.is_some() {
            break;
        }
        r.pump(Duration::from_millis(50)).unwrap()
    }
    println!("node {}", r.node.is_some());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = tx.send(l);
        }
    });
    loop {
        let l = match rx.try_recv() {
            Ok(l) => l,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                r.pump(Duration::from_millis(5)).unwrap();
                continue;
            }
            _ => break,
        };
        let v: Vec<&str> = l.splitn(2, ' ').collect();
        let n: Vec<i32> = v.get(1).map_or(vec![], |x| {
            x.split(' ').filter_map(|x| x.parse().ok()).collect()
        });
        match v[0] {
            "move" => r.point(n[0] as u16, n[1] as u16),
            "nudge" => r.nudge(n[0] as i16, n[1] as i16),
            "button" => r.button(n[0] as u8, n[1] == 1),
            "wheel" => r.wheel(n[0] as i16, n[1] as i16),
            "key" => r.key(n[0] as u16, n[1] == 1),
            "put" => println!("put {}", r.put(&Clip::Text(v[1].replace("\\n", "\n")))),
            "image" => println!("put {}", r.put(&Clip::Image(std::fs::read(v[1]).unwrap()))),
            "files" => println!("put {}", r.put(&Clip::Files(vec![v[1].into()]))),
            "take" => println!(
                "{}",
                match r.take() {
                    Clip::Text(t) => format!("text {t:?}"),
                    Clip::Files(v) => format!("files {v:?}"),
                    Clip::Image(p) => format!("image {}", p.len()),
                    c => format!("{c:?}"),
                }
            ),
            _ => (),
        }
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {}
