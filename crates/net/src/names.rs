//! 受け取ったファイルの名前を、安全な形にする

/// 相手の言う名前を、この機械で使えるファイル名にする。長すぎる物は、終わりの種類（.pdf など）を残して縮める（Linux は 255 バイトまで。重なったときの「 (2)」の分も空けておく）
pub fn safe(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = n
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim_end_matches(['.', ' ']).trim_start_matches(' ');
    let (a, x) = match s.rfind('.') {
        Some(i) if i > 0 && s.len() - i <= 20 => s.split_at(i),
        _ => (s, ""),
    };
    let mut k = 0;
    for c in a.chars() {
        if k + c.len_utf8() + x.len() > 230 {
            break;
        }
        k += c.len_utf8()
    }
    let s = format!("{}{x}", a[..k].trim_end_matches(' '));
    let b = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if s.is_empty() {
        "file".into()
    } else if matches!(&b[..], "CON" | "PRN" | "AUX" | "NUL")
        || b.len() == 4
            && (b.starts_with("COM") || b.starts_with("LPT"))
            && b.ends_with(|c: char| c.is_ascii_digit())
    {
        format!("_{s}")
    } else {
        s
    }
}
#[cfg(test)]
mod names {
    #[test]
    fn long_ones() {
        let a = super::safe(&("あ".repeat(130) + ".pdf"));
        assert!(
            a.len() <= 234 && a.ends_with(".pdf") && a.starts_with("ああ"),
            "{a}"
        );
        assert_eq!(super::safe(&"い".repeat(300)).chars().count(), 76);
        assert_eq!(
            [
                super::safe(".bashrc"),
                super::safe("a/con.txt"),
                super::safe("  .. ")
            ],
            [".bashrc", "_con.txt", "file"]
        )
    }
}
