//! 知らせ・はい／いいえ・登録のやり取り
use super::*;

pub fn notice(m: &str) {
    notice::tell("画面の遠隔操作", m)
}
pub fn status(m: &str) {
    if m != "待っています" {
        notice(m)
    }
}
/// 番号を確かめる。番号は、たたまれても見えるよう題に出す。番号の無い問い（全部の取り消しなど）は、もらった文をそのまま出す。知らせが閉じられたら「いいえ」、知らせを出せない机なら None
pub fn confirm(m: &str, ok: impl Fn() -> bool) -> Option<bool> {
    let n = m
        .lines()
        .map(|l| l.trim_matches(['　', ' ']))
        .find(|l| l.len() == 7 && l.chars().all(|c| c.is_ascii_digit() || c == ' '));
    let (a, b) = match n { Some(n) => (format!("番号は {n} ですか？"), "端末の画面と同じ番号なら「はい」。その端末から、この画面を見て操作できるようになります。違うときは「いいえ」。".to_string()), None => { let (a, b) = m.split_once('\n').unwrap_or((m, "")); (a.to_owned(), b.to_owned()) } };
    notice::ask(&a, &b, &["いいえ", "はい"], ok)
        .ok()
        .map(|r| r.0 == Some(1))
}
/// 鍵の受け渡しは、この机のクリップボードで
pub(crate) fn desk<T>(f: impl FnOnce(&mut Room) -> T) -> Option<T> {
    let mut r = Room::new()
        .map_err(|e| notice(&format!("クリップボードを使えません（{e}）")))
        .ok()?;
    Some(f(&mut r))
}
pub fn ask() -> Option<String> {
    let mut note = "端末のページに出ている「この端末の鍵」（tsh1 で始まる 1 行）を、この机でコピーしてから、下を押してください。".to_string();
    loop {
        if !notice::ask("端末の鍵を登録", &note, &["やめる", "コピーした"], || true)
            .is_ok_and(|r| r.0 == Some(1))
        {
            return None;
        }
        if let Some(Clip::Text(t)) = desk(|r| r.take()) {
            if t.trim().starts_with("tsh1 ") && t.trim().lines().count() == 1 {
                return Some(t.trim().into());
            }
        }
        note = "コピーされているのは鍵ではないようです。tsh1 で始まる 1 行をコピーしてから、もう一度押してください。".into()
    }
}
pub fn give(k: &str) {
    let ok = desk(|r| {
        let ok = r.put(&Clip::Text(k.into()));
        for _ in 0..10 {
            let _ = r.pump(Duration::from_millis(50));
        }
        ok
    })
    .unwrap_or(false);
    if ok {
        notice::tell("この端末を許しました", "この機械の鍵を、クリップボードに入れました。端末のページの「機械に出た鍵」に貼り付けてください（見られてもよい鍵です）。")
    } else {
        notice(&format!("この端末を許しました。この機械の鍵: {k}"))
    }
}
pub fn show_code(c: &str, u: &str) -> bool {
    let Some(q) = crate::qr::make(format!("{u}#{c}").as_bytes()) else {
        notice("アドレスが長すぎて QR にできません");
        return true;
    };
    if let Err(e) = crate::x::squares(
        &q,
        "携帯で読み取り、番号を確かめるまで閉じないでください",
        Duration::from_secs(600),
    ) {
        {
            let m = format!("QR の窓を出せません（{e}）。端末（黒い窓）で tsh --desk --pair 名前 --text と打つと、コードを字で出せます");
            eprintln!("{m}");
            notice(&m)
        }
    }
    true
}
