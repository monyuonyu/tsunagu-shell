//! 登録の窓（渡すのは、見られてもよい鍵だけ）。欄の中身は Windows の部品、まわりは自分で描く
use super::*;

pub(crate) static HOT: AtomicIsize = AtomicIsize::new(0);
pub(crate) static SAID: Mutex<(String, bool)> = Mutex::new((String::new(), false));
pub(crate) static MINE: Mutex<String> = Mutex::new(String::new());
pub(crate) fn spots() -> [Rc; 6] {
    let f = |l: i32, t: i32, r: i32, b: i32| Rc {
        l: dp(l),
        t: dp(t),
        r: dp(r),
        b: dp(b),
    };
    [
        f(60, 74, 366, 112),
        f(376, 74, 460, 112),
        f(60, 190, 210, 228),
        f(220, 190, 460, 228),
        f(60, 306, 460, 384),
        f(60, 434, 460, 476),
    ]
} // 自分の鍵・コピー・名前・番地・相手の鍵・登録する
pub(crate) fn add_open(p: H) {
    if ADD.load(SeqCst) != 0 {
        unsafe {
            SetForegroundWindow(ADD.load(SeqCst));
        }
        return;
    }
    match identity(dir()) {
        Ok(i) => *MINE.lock().unwrap() = key_line(&i, &host()),
        Err(e) => return tell(p, &e.to_string()),
    }
    *SAID.lock().unwrap() = Default::default();
    let h = frame("tsh-add", "相手を追加", 0x00ca0000, 484, 498);
    let s = spots();
    for (i, id, st, hint) in [
        (2, 3, 0x80, "リビングのパソコン"),
        (3, 4, 0x80, "192.168.1.10:7411"),
        (4, 5, 0x44, ""),
    ] {
        unsafe {
            let r = s[i];
            let e = CreateWindowExW(
                0,
                w("EDIT").as_ptr(),
                null_mut(),
                0x5001_0000 | st,
                r.l + dp(10),
                r.t + dp(9),
                r.r - r.l - dp(20),
                r.b - r.t - dp(16),
                h,
                id,
                0,
                null_mut(),
            );
            SendMessageW(e, 0x30, font(15, 400) as usize, 1);
            SendMessageW(e, 0x1501, 1, w(hint).as_ptr() as isize);
        }
    }
    ADD.store(h, SeqCst);
    unsafe {
        ShowWindow(h, 5);
        SetFocus(child(h, 3));
    }
}
pub(crate) fn draw_add(h: H, a: &Art, _: Rc) {
    let l = look();
    let s = spots();
    let hot = HOT.load(SeqCst);
    for (n, y, t, u) in [
        (
            "1",
            18,
            "この機械の鍵を、相手に渡す",
            "コピーして、見たい機械の「つなぐ」の設定で「鍵で端末を登録」を押します",
        ),
        ("2", 134, "相手の名前と番地", "名前は好きに付けられます"),
        (
            "3",
            250,
            "相手の鍵を貼り付ける",
            "相手の機械に出た、tsh1 で始まる 1 行です",
        ),
    ] {
        let c = Rc {
            l: dp(20),
            t: dp(y),
            r: dp(46),
            b: dp(y + 26),
        };
        a.slab(c, dp(13), l.tint, 255, None);
        a.say(c, n, 14, 700, l.key, 0x25);
        a.say(
            Rc {
                l: dp(60),
                t: dp(y - 1),
                r: dp(470),
                b: dp(y + 25),
            },
            t,
            16,
            600,
            l.ink,
            0x24,
        );
        a.say(
            Rc {
                l: dp(60),
                t: dp(y + 25),
                r: dp(474),
                b: dp(y + 47),
            },
            u,
            12,
            400,
            l.soft,
            0x24,
        )
    }
    a.slab(s[0], dp(8), l.tint, 255, None);
    a.say(
        Rc {
            l: s[0].l + dp(12),
            r: s[0].r - dp(10),
            ..s[0]
        },
        &MINE.lock().unwrap(),
        13,
        400,
        l.ink,
        0x24,
    );
    button(a, s[1], "\u{e8c8}", "コピー", false, hot == 1);
    let f = unsafe { GetFocus() };
    for (i, id) in [(2, 3), (3, 4), (4, 5)] {
        a.slab(
            s[i],
            dp(8),
            l.card,
            255,
            Some(if f != 0 && f == child(h, id) {
                l.key
            } else {
                l.line
            }),
        )
    }
    button(a, s[5], "", "登録する", true, hot == 5);
    let m = SAID.lock().unwrap();
    a.say(
        Rc {
            l: dp(60),
            t: dp(388),
            r: dp(464),
            b: dp(430),
        },
        &m.0,
        13,
        400,
        if m.1 {
            if l.dark {
                0xffa59a
            } else {
                0xb3261e
            }
        } else {
            l.soft
        },
        0,
    )
}
pub(crate) fn add_say(h: H, m: &str, bad: bool) {
    *SAID.lock().unwrap() = (m.into(), bad);
    redraw(h)
}
pub(crate) fn add_done(h: H) {
    let at = words(child(h, 4)).trim().to_owned();
    if at.is_empty() {
        return add_say(h, "番地を入れてください", true);
    }
    let at = crate::spell(&at, 7411);
    let n = words(child(h, 3)).trim().to_owned();
    if n.is_empty() {
        return add_say(h, "名前を入れてください", true);
    }
    match crate::note(dir(), &n, &at, words(child(h, 5)).trim()) {
        Ok(()) => {
            unsafe {
                DestroyWindow(h);
            }
            say(&format!("「{n}」を登録しました"), false);
            fill()
        }
        Err(e) => add_say(h, &e.to_string(), true),
    }
}
pub(crate) unsafe extern "system" fn add(h: H, m: u32, a: usize, l: isize) -> isize {
    scale(h);
    match m {
        0x2e0 => {
            moved(h, l);
            let s = spots();
            for (i, id) in [(2, 3), (3, 4), (4, 5)] {
                let (r, e) = (s[i], child(h, id));
                SetWindowPos(
                    e,
                    0,
                    r.l + dp(10),
                    r.t + dp(9),
                    r.r - r.l - dp(20),
                    r.b - r.t - dp(16),
                    0x14,
                );
                SendMessageW(e, 0x30, font(15, 400) as usize, 1);
            }
            0
        }
        0x0f => {
            paint(h, |x, r| draw_add(h, x, r));
            0
        }
        0x14 => 1,
        0x133 | 0x138 => {
            static B: AtomicIsize = AtomicIsize::new(0);
            let k = look();
            if B.load(SeqCst) == 0 {
                B.store(CreateSolidBrush(bgr(k.card)), SeqCst)
            }
            SetTextColor(a as H, bgr(k.ink));
            SetBkColor(a as H, bgr(k.card));
            B.load(SeqCst)
        }
        0x200 => {
            let p = at(l);
            let n = [1, 5]
                .into_iter()
                .find(|i| inside(spots()[*i], p))
                .unwrap_or(0) as isize;
            if HOT.swap(n, SeqCst) != n {
                redraw(h)
            }
            leave(h);
            0
        }
        0x2a3 => {
            HOT.store(0, SeqCst);
            redraw(h);
            0
        }
        0x202 => {
            let p = at(l);
            if inside(spots()[1], p) {
                let ok = board::text(h, &MINE.lock().unwrap().clone());
                add_say(
                    h,
                    if ok {
                        "この機械の鍵をコピーしました"
                    } else {
                        "コピーできませんでした"
                    },
                    !ok,
                )
            } else if inside(spots()[5], p) {
                add_done(h)
            } else {
                for (i, id) in [(2, 3), (3, 4), (4, 5)] {
                    if inside(spots()[i], p) {
                        SetFocus(child(h, id));
                    }
                }
            }
            0
        }
        0x111 => {
            match (a & 0xffff, a >> 16) {
                (6, _) | (1, 0) => add_done(h),
                (2, 0) => {
                    DestroyWindow(h);
                }
                (3..=5, 0x100 | 0x200) => redraw(h),
                _ => (),
            }
            0
        }
        TEST_SAID => {
            let s = SAID.lock().unwrap().0.clone();
            SetWindowTextW(h, w(&s).as_ptr());
            0
        }
        0x10 => {
            DestroyWindow(h);
            0
        }
        2 => {
            ADD.store(0, SeqCst);
            0
        }
        _ => DefWindowProcW(h, m, a, l),
    }
}
