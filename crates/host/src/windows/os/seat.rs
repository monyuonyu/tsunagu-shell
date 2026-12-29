//! だれの権限で動くか・いま人が見ている面（ふだんの机・サインイン・UAC）
use super::*;

/// サインインしている人の鍵。SYSTEM で動く「手と目」だけが取れる
pub(crate) fn seated() -> Option<H> {
    unsafe {
        let mut s = 0;
        ProcessIdToSessionId(std::process::id(), &mut s);
        let mut t = 0;
        (WTSQueryUserToken(s, &mut t) != 0).then_some(t)
    }
}
pub(crate) fn strong() -> bool {
    std::env::args().any(|a| a == "--hands")
}
/// ファイルに触るときは、必ずサインインしている本人の権限で。本人がいなければ何もしない
pub fn as_user<T>(f: impl FnOnce() -> T) -> Option<T> {
    if !strong() {
        return Some(f());
    }
    unsafe {
        let t = seated()?;
        let ok = ImpersonateLoggedOnUser(t) != 0;
        CloseHandle(t);
        if !ok {
            return None;
        }
        let r = f();
        if RevertToSelf() == 0 {
            std::process::abort()
        }
        Some(r)
    }
}
/// 受け取ったファイルの置き場（本人の一時フォルダ）
pub fn inbox() -> Option<std::path::PathBuf> {
    let home = if strong() {
        let t = seated()?;
        let mut b = [0u16; 300];
        let mut n = 300;
        let ok = unsafe {
            let r = GetUserProfileDirectoryW(t, b.as_mut_ptr(), &mut n);
            CloseHandle(t);
            r != 0
        };
        if !ok {
            return None;
        }
        std::path::PathBuf::from(String::from_utf16_lossy(
            &b[..b.iter().position(|c| *c == 0)?],
        ))
    } else {
        std::path::PathBuf::from(std::env::var_os("USERPROFILE")?)
    };
    Some(home.join(r"AppData\Local\Temp\tsunagu-clip"))
}

/// いま人が見ている面（ふだんの机・サインインの画面・UAC）に、この糸を移す。移れないとき（ふつうの権限）は今のまま。いつもは 0.1 秒に 1 回だけ見る
pub fn follow(now: bool) {
    #[link(name = "user32")]
    extern "system" {
        fn GetThreadDesktop(t: u32) -> H;
    }
    struct Face(H, H);
    impl Drop for Face {
        fn drop(&mut self) {
            if self.0 != 0 {
                unsafe {
                    SetThreadDesktop(self.1);
                    CloseDesktop(self.0);
                }
            }
        }
    } // 糸が終わるとき、始めの面に戻してから手放す
    thread_local!(static AT: std::cell::RefCell<(Face, String, Option<std::time::Instant>)> = const { std::cell::RefCell::new((Face(0, 0), String::new(), None)) });
    AT.with_borrow_mut(|a| {
        if !now && a.2.is_some_and(|t| t.elapsed().as_millis() < 100) {
            return;
        }
        a.2 = Some(std::time::Instant::now());
        let Some((d, n)) = front() else { return };
        let first = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
        if n == a.1 || unsafe { SetThreadDesktop(d) } == 0 {
            unsafe {
                CloseDesktop(d);
            }
            return;
        }
        if a.0 .0 != 0 {
            unsafe {
                CloseDesktop(a.0 .0);
            }
        } else {
            a.0 .1 = first
        }
        LOCKED.store(n != "Default", SeqCst);
        (a.0 .0, a.1) = (d, n)
    })
}
pub(crate) static LOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn front() -> Option<(H, String)> {
    unsafe {
        let d = OpenInputDesktop(0, 0, 0x1000_0000);
        if d == 0 {
            return None;
        }
        let mut b = [0u16; 64];
        let mut n = 0;
        GetUserObjectInformationW(d, 2, b.as_mut_ptr(), 128, &mut n);
        Some((
            d,
            String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]),
        ))
    }
}
/// サインインした人の机が出ているか（鍵のかかった画面には、はい・いいえを出さない）
pub fn at_desk() -> bool {
    front().is_some_and(|(d, n)| {
        unsafe {
            CloseDesktop(d);
        }
        n == "Default"
    })
}
