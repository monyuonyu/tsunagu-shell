//! 机の「知らせ」を直接頼む（org.freedesktop.Notifications）。押しボタンを付けて、答えを待つこともできる
use crate::dbus::{s, table, Bus, V};
use std::{io::Result, time::Duration};
const N: &str = "org.freedesktop.Notifications";
const AT: &str = "/org/freedesktop/Notifications";
fn plain(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn show(b: &mut Bus, head: &str, body: &str, keys: &[(&str, &str)], stay: bool) -> Result<u32> {
    let k = V::A(
        "s".into(),
        keys.iter().flat_map(|(a, t)| [s(a), s(t)]).collect(),
    );
    let mut h = vec![("urgency", V::Y(if stay { 2 } else { 1 }))];
    if stay {
        h.push(("resident", V::B(true)))
    }
    let r = b.call(
        N,
        AT,
        N,
        "Notify",
        vec![
            s("つなぐ"),
            V::U(0),
            s("tsunagu"),
            s(head),
            s(&plain(body)),
            k,
            table(h),
            V::I(if stay { 0 } else { -1 }),
        ],
    )?;
    Ok(r.body.first().and_then(V::num).unwrap_or(0) as u32)
}
pub fn tell(head: &str, body: &str) {
    if let Err(e) = Bus::session().and_then(|mut b| show(&mut b, head, body, &[], false)) {
        eprintln!("知らせを出せない: {e}")
    }
}
/// 押された物の番号（0 から）。閉じられた・ok が偽になった・出せなかったら None。もう 1 つは「本人が閉じた」か
/// 押しボタンを出せない机なら Err（「断られた」と取り違えないため）
pub fn ask(
    head: &str,
    body: &str,
    keys: &[&str],
    ok: impl Fn() -> bool,
) -> std::result::Result<(Option<usize>, bool), String> {
    let go = || -> Result<(Option<usize>, bool)> {
        let mut b = Bus::session()?;
        let can = b.call(N, AT, N, "GetCapabilities", vec![])?;
        if !can
            .body
            .first()
            .is_some_and(|l| l.list().iter().any(|x| x.text() == Some("actions")))
        {
            return Err(std::io::Error::other(
                "この机の知らせには、ボタンを付けられません",
            ));
        }
        b.want(&format!("type='signal',interface='{N}',path='{AT}'"))?;
        let names: Vec<String> = (0..keys.len()).map(|i| format!("k{i}")).collect();
        let k: Vec<(&str, &str)> = names.iter().zip(keys).map(|(a, t)| (&a[..], *t)).collect();
        let id = show(&mut b, head, body, &k, true)?;
        let own = b
            .call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetNameOwner",
                vec![s(N)],
            )?
            .body
            .first()
            .and_then(V::text)
            .unwrap_or("")
            .to_owned();
        loop {
            if !ok() {
                let _ = b.call(N, AT, N, "CloseNotification", vec![V::U(id)]);
                return Ok((None, false));
            }
            let Some(m) = b.next(Duration::from_millis(200))? else {
                continue;
            };
            if m.kind != 4 || m.from != own || m.body.first().and_then(V::num) != Some(id as i64) {
                continue;
            }
            match &m.name[..] {
                "ActionInvoked" => {
                    let r = m
                        .body
                        .get(1)
                        .and_then(V::text)
                        .and_then(|t| names.iter().position(|n| n == t));
                    if r.is_some() {
                        let _ = b.call(N, AT, N, "CloseNotification", vec![V::U(id)]);
                        return Ok((r, false));
                    }
                }
                "NotificationClosed" => return Ok((None, true)),
                _ => (),
            }
        }
    };
    go().map_err(|e| {
        eprintln!("たずねられない: {e}");
        e.to_string()
    })
}
