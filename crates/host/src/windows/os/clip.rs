//! クリップボードの、見せる側だけの扱い（変わるのを待つ・サインインの画面では打ち込む）。出し入れそのものは board.rs
use super::*;
use crate::board;

/// いまのクリップボード。fresh なら、変わるのを 2 秒まで待つ
pub fn clip_take(fresh: bool) -> Got {
    if fresh {
        let (was, t) = (board::seq(), Instant::now());
        while board::seq() == was {
            if t.elapsed().as_secs() >= 2 {
                return Got::Same;
            }
            std::thread::sleep(Duration::from_millis(20))
        }
        std::thread::sleep(Duration::from_millis(60))
    }
    let got = board::take(0);
    if strong() && !matches!(got, board::Got::Files(_)) {
        if let Some(v) = asked() {
            return Got::Files(v);
        }
    }
    match got {
        board::Got::Text(t) => Got::Text(t),
        board::Got::Files(v) => Got::Files(v),
        board::Got::Image(p) => Got::Image(p),
        board::Got::Other => Got::Other,
        board::Got::No | board::Got::Busy => Got::No,
    }
}
/// 本人の権限の係（通知領域の印）に、コピーされているファイルを聞く。Windows 11 は、本人のソフトがコピーした
/// ファイルの形を SYSTEM のプロセスに見せない（文字は見えるのに、ファイルは「空」に見える。2026-12-29 実物で確認）
fn asked() -> Option<Vec<std::path::PathBuf>> {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(c: *const u16, t: *const u16) -> H;
        fn SendMessageTimeoutW(
            h: H,
            m: u32,
            a: usize,
            l: isize,
            f: u32,
            ms: u32,
            r: *mut usize,
        ) -> isize;
    }
    let mut n = 0;
    let sent = unsafe {
        let h = FindWindowW(w(TRAY_CLASS).as_ptr(), null_mut());
        h != 0 && SendMessageTimeoutW(h, FILES_PLEASE, 0, 0, 2, 2000, &mut n) != 0
    };
    if !sent || n == 0 {
        return None;
    }
    let p = inbox()?.join(LISTED);
    // 本人のファイルなので、本人の権限で読む
    let l = as_user(|| {
        let l = std::fs::read_to_string(&p);
        let _ = std::fs::remove_file(&p);
        l
    })?
    .ok()?;
    let v: Vec<_> = l.lines().map(Into::into).collect();
    (!v.is_empty()).then_some(v)
}
/// 聞かれたので、コピーされているファイルの場所を書き出す（1 行に 1 つ）。戻りは数
pub(crate) fn answer(h: H) -> usize {
    let v = board::listed(h);
    if v.is_empty() {
        return 0;
    }
    let l: Vec<_> = v.iter().map(|p| p.to_string_lossy()).collect();
    let ok = inbox().is_some_and(|d| {
        std::fs::create_dir_all(&d).is_ok() && std::fs::write(d.join(LISTED), l.join("\n")).is_ok()
    });
    if ok {
        v.len()
    } else {
        0
    }
}
const LISTED: &str = "listed.txt";
/// 文字を入れる。サインインや UAC の画面では、いまの欄へ打ち込む。0 だめ・2 入れた・3 打ち込んだ
pub fn clip_text(t: &str) -> u8 {
    if !at_desk() {
        typed(t);
        3
    } else if board::text(0, t) {
        2
    } else {
        0
    }
}
pub fn clip_image(p: &[u8]) -> bool {
    board::image(0, p)
}
pub fn clip_files(v: &[std::path::PathBuf]) -> bool {
    board::files(0, v)
}
