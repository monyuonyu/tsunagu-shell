//! 試験用。 server: 仮の知らせの係（答えは引数の順に返す） ask: たずねて答えを出す qr 文字: QR の窓を 6 秒
#[cfg(target_os = "linux")]
fn main() {
    use std::time::{Duration, Instant};
    use tsunagu_host::{dbus::*, notice, x};
    let a: Vec<String> = std::env::args().skip(1).collect();
    match &a[0][..] {
        "server" => {
            let mut b = Bus::session().unwrap();
            b.call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "RequestName",
                vec![s("org.freedesktop.Notifications"), V::U(4)],
            )
            .unwrap();
            println!("ready");
            let mut n = 0u32;
            let mut plan = a[1..].iter();
            let mut due: Option<(Instant, u32, String)> = None;
            loop {
                if let Some((t, id, w)) = due.take() {
                    if Instant::now() < t {
                        due = Some((t, id, w))
                    } else {
                        let p = "/org/freedesktop/Notifications";
                        if w == "close" {
                            b.emit(
                                p,
                                "org.freedesktop.Notifications",
                                "NotificationClosed",
                                vec![V::U(id), V::U(2)],
                            )
                            .unwrap()
                        } else if w == "other" {
                            b.emit(
                                p,
                                "org.freedesktop.Notifications",
                                "ActionInvoked",
                                vec![V::U(id + 50), s("k1")],
                            )
                            .unwrap()
                        } else if w != "wait" {
                            b.emit(
                                p,
                                "org.freedesktop.Notifications",
                                "ActionInvoked",
                                vec![V::U(id), s(&w)],
                            )
                            .unwrap()
                        }
                    }
                }
                if let Some(m) = b.next(Duration::from_millis(50)).unwrap() {
                    if m.name == "Notify" {
                        n += 1;
                        println!(
                            "出た {:?} / {:?} / {:?}",
                            m.body[3].text().unwrap(),
                            m.body[4].text().unwrap(),
                            m.body[5]
                                .list()
                                .iter()
                                .filter_map(V::text)
                                .collect::<Vec<_>>()
                        );
                        b.answer(&m, vec![V::U(n)], &[]).unwrap();
                        if let Some(w) = plan.next() {
                            due = Some((Instant::now() + Duration::from_millis(300), n, w.clone()))
                        }
                    } else if m.name == "CloseNotification" {
                        println!("消した {}", m.body[0].num().unwrap());
                        b.answer(&m, vec![], &[]).unwrap()
                    }
                }
            }
        }
        "ask" => {
            let t = Instant::now();
            println!(
                "{:?}",
                notice::ask(
                    "番号は 123 456 ですか？",
                    "a<b>&c",
                    &["いいえ", "はい"],
                    || t.elapsed() < Duration::from_secs(2)
                )
            )
        }
        "tell" => notice::tell("題", "中身"),
        "qrtext" => {
            for r in tsunagu_host::qr_make(&a[1]).unwrap() {
                println!(
                    "{}",
                    r.iter()
                        .map(|b| if *b { '1' } else { '0' })
                        .collect::<String>()
                )
            }
        }
        _ => x::squares(
            &tsunagu_host::qr_make(&a[1]).unwrap(),
            "携帯で読み取ってください",
            Duration::from_secs(6),
        )
        .unwrap(),
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {}
