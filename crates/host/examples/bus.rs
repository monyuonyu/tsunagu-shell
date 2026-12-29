//! 試験用: 机の D-Bus と話す。読むだけの頼みと、自分あての往復だけ
#[cfg(target_os = "linux")]
fn main() {
    use std::{
        io::{Read, Seek, Write},
        os::fd::AsRawFd,
        time::{Duration, Instant},
    };
    use tsunagu_host::dbus::*;
    let mut b = Bus::session().unwrap();
    println!("名前 {}", b.me.starts_with(':'));
    let r = b
        .call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "ListNames",
            vec![],
        )
        .unwrap();
    println!(
        "机 {}",
        r.body[0]
            .list()
            .iter()
            .any(|n| n.text() == Some("org.gnome.Shell"))
    );
    let r = b
        .call(
            "org.gnome.Mutter.DisplayConfig",
            "/org/gnome/Mutter/DisplayConfig",
            "org.gnome.Mutter.DisplayConfig",
            "GetCurrentState",
            vec![],
        )
        .unwrap();
    println!(
        "画面 {}",
        r.body[1].list()[0].list()[0].list()[0].text().unwrap()
    );
    println!(
        "大きさ {:?}",
        r.body[1].list()[0].list()[1]
            .list()
            .iter()
            .find(|m| m.list()[6].get("is-current").is_some())
            .map(|m| (m.list()[1].num().unwrap(), m.list()[2].num().unwrap()))
            .unwrap()
    );
    println!(
        "断り {}",
        b.call("org.gnome.Shell", "/nai", "a.b", "Nai", vec![])
            .unwrap_err()
    );
    let me = b.me.clone();
    let j = std::thread::spawn(move || {
        let mut c = Bus::session().unwrap();
        let t = Instant::now();
        for i in 0..500 {
            let r = c
                .call(
                    &me,
                    "/x",
                    "a.b",
                    "Hai",
                    vec![V::I(i), table(vec![("k", s("日本語"))])],
                )
                .unwrap();
            assert_eq!(r.body[0], V::I(i))
        }
        println!("往復 {:.2} ms", t.elapsed().as_secs_f64() * 2.0);
        let mut r = c.call(&me, "/x", "a.b", "Fd", vec![]).unwrap();
        let mut f = std::fs::File::from(r.fds.remove(0));
        let mut t = String::new();
        f.rewind().unwrap();
        f.read_to_string(&mut t).unwrap();
        println!("口 {t}")
    });
    let mut f = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(std::env::temp_dir().join("tsu-fd"))
        .unwrap();
    f.write_all("中身".as_bytes()).unwrap();
    while !j.is_finished() {
        if let Some(m) = b.next(Duration::from_millis(50)).unwrap() {
            if m.kind == 1 {
                if m.name == "Fd" {
                    b.answer(&m, vec![V::H(0)], &[f.as_raw_fd()]).unwrap()
                } else {
                    let v = m.body[0].clone();
                    b.answer(&m, vec![v], &[]).unwrap()
                }
            }
        }
    }
    j.join().unwrap();
}
#[cfg(not(target_os = "linux"))]
fn main() {}
