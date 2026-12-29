//! 上の端に触れると出る帯
use super::*;

/// 帯の道具
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tool {
    Full,
    File,
    Win,
    Tab,
    Sound,
    /// 見る画面（ALL なら全部）
    Pane(u8),
    Cut,
}
impl Tool {
    /// 帯に並べる順。n は相手の画面の数（1 枚なら、画面のボタンは出さない）
    pub(crate) fn all(n: usize) -> Vec<Tool> {
        let mut v = vec![Tool::Full, Tool::File, Tool::Win, Tool::Tab, Tool::Sound];
        if n > 1 {
            v.extend((0..n.min(9) as u8).map(Tool::Pane));
            v.push(Tool::Pane(ALL))
        }
        v.push(Tool::Cut);
        v
    }
    /// 絵（Segoe の記号。空なら自分で描く）と文
    fn face(self, v: &View) -> (&'static str, String) {
        let full = v.full.is_some();
        let loud = v.song.lock().is_ok_and(|g| g.is_some());
        let (g, t) = match self {
            Tool::Full if full => ("\u{e73f}", "窓に戻す"),
            Tool::Full => ("\u{e740}", "全画面"),
            Tool::File => ("\u{e8a5}", "ファイル"),
            Tool::Win => ("", "Win キー"),
            Tool::Tab => ("\u{e7c4}", "Alt＋Tab"),
            Tool::Sound if loud => ("\u{e74f}", "音を止める"),
            Tool::Sound => ("\u{e767}", "音"),
            Tool::Pane(ALL) => ("", "全部"),
            Tool::Pane(k) => return ("", format!("画面 {}", k as usize + 1)),
            Tool::Cut => ("\u{e711}", "切る"),
        };
        (g, t.into())
    }
}
/// 帯の四角。c は道具の数。窓が狭ければ、1 つずつを詰める
fn bar(h: H, c: usize) -> Rc {
    let mut r = Rc::default();
    unsafe { GetClientRect(h, &mut r) };
    let n = c as i32 * dp(74).min((r.r - dp(32)).max(0) / c as i32) + dp(12);
    Rc {
        l: (r.r - n) / 2,
        t: dp(8),
        r: (r.r + n) / 2,
        b: dp(70),
    }
}
/// 帯の中の i 番目
fn knob(b: Rc, i: usize, c: usize) -> Rc {
    let k = (b.r - b.l - dp(12)) / c as i32;
    let l = b.l + dp(6) + i as i32 * k;
    Rc {
        l,
        t: b.t + dp(6),
        r: l + k,
        b: b.b - dp(6),
    }
}
impl View {
    /// 矢印が帯の上にあるか。上の端に触れたら帯を出し、離れたらしまう。moving は、動いただけの知らせか
    pub(super) fn over_bar(&mut self, h: H, p: (i32, i32), moving: bool) -> bool {
        let c = Tool::all(self.scr.1).len();
        let b = bar(h, c);
        let on = if self.bar.is_some() {
            let near = Rc {
                l: b.l - dp(10),
                t: 0,
                r: b.r + dp(10),
                b: b.b + dp(10),
            };
            inside(near, p)
        } else {
            moving
                && p.1 < dp(8)
                && inside(
                    Rc {
                        t: 0,
                        b: dp(8),
                        ..b
                    },
                    p,
                )
        };
        let now = on.then(|| (0..c).find(|i| inside(knob(b, *i, c), p)));
        if now != self.bar {
            self.bar = now;
            let r = Rc {
                l: b.l - 2,
                t: 0,
                r: b.r + 2,
                b: b.b + 2,
            };
            unsafe { InvalidateRect(h, &r, 0) };
        }
        on
    }
    pub(super) fn draw_bar(&self, h: H, m: H, a: &Art) {
        let it = Tool::all(self.scr.1);
        let b = bar(h, it.len());
        let Some(hot) = self.bar else {
            // しまっている間は、ここに触れると出るという印だけ
            let x = (b.l + b.r) / 2;
            let r = Rc {
                l: x - dp(26),
                t: dp(4),
                r: x + dp(26),
                b: dp(9),
            };
            return a.slab(r, dp(3), 0x8b949e, 170, None);
        };
        a.slab(b, dp(14), 0x24292f, 240, Some(0x3b424a));
        for (n, &t) in it.iter().enumerate() {
            let k = knob(b, n, it.len());
            if hot == Some(n) {
                let c = if t == Tool::Cut { 0xc2392f } else { 0x3b434d };
                a.slab(k, dp(9), c, 255, None)
            }
            let (glyph, text) = t.face(self);
            let mut on = false;
            match t {
                Tool::Pane(p) => {
                    on = p == self.scr.0;
                    draw_pane(a, k, p, on)
                }
                Tool::Win => draw_win(m, k),
                _ => a.say(
                    Rc {
                        b: k.t + dp(30),
                        ..k
                    },
                    glyph,
                    17,
                    0,
                    0xffffff,
                    0x25,
                ),
            }
            let under = Rc {
                t: k.t + dp(28),
                ..k
            };
            a.say(under, &text, 11, if on { 600 } else { 400 }, 0xe4e7ea, 0x25)
        }
    }
}
/// 画面の絵。中に番号、「全部」なら 2 つ並べる。見ている物は青
fn draw_pane(a: &Art, k: Rc, p: u8, on: bool) {
    let x = (k.l + k.r) / 2;
    let c = if on { 0x4c8df0 } else { 0x24292f };
    let q = Rc {
        l: x - dp(13),
        t: k.t + dp(6),
        r: x + dp(13),
        b: k.t + dp(26),
    };
    if p != ALL {
        a.slab(q, dp(4), c, 255, Some(0xffffff));
        return a.say(q, &(p as usize + 1).to_string(), 12, 600, 0xffffff, 0x25);
    }
    for d in [-1, 1] {
        let r = Rc {
            l: x + d * dp(9) - dp(8),
            t: q.t + dp(2),
            r: x + d * dp(9) + dp(8),
            b: q.b - dp(2),
        };
        a.slab(r, dp(3), c, 255, Some(0xffffff))
    }
}
/// Windows の印（四角 4 つ）
fn draw_win(m: H, k: Rc) {
    let (x, y) = ((k.l + k.r) / 2, k.t + dp(15));
    for (i, j) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
        let q = Rc {
            l: x + i * dp(8),
            t: y + j * dp(8),
            r: x + i * dp(8) + dp(7),
            b: y + j * dp(8) + dp(7),
        };
        unsafe {
            let n = CreateSolidBrush(0xffffff);
            FillRect(m, &q, n);
            DeleteObject(n);
        }
    }
}
