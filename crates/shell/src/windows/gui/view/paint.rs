//! 窓に描く所（相手の絵・知らせ・帯）
use super::*;

/// 相手の画面を、縦横の比を保って窓の真ん中に置く
pub(crate) fn place(h: H, a: i32, b: i32) -> Rc {
    let mut r = Rc::default();
    unsafe {
        GetClientRect(h, &mut r);
    }
    let (cw, ch) = (r.r.max(1) as i64, r.b.max(1) as i64);
    let (x, y) = if cw * b as i64 <= ch * a as i64 {
        (cw, cw * b as i64 / a as i64)
    } else {
        (ch * a as i64 / b as i64, ch)
    };
    let (x, y) = if (x - a as i64).abs() <= 2 {
        (a as i64, b as i64)
    } else {
        (x, y)
    };
    let (l, t) = ((cw - x) / 2, (ch - y) / 2);
    Rc {
        l: l as i32,
        t: t as i32,
        r: (l + x) as i32,
        b: (t + y) as i32,
    }
}
impl View {
    /// 描き直しが要る所だけを、裏の紙に描いてから一度に写す（ちらつかせない）
    pub(super) unsafe fn paint(&mut self, h: H) {
        #[link(name = "gdi32")]
        extern "system" {
            fn SetWindowOrgEx(d: H, x: i32, y: i32, p: P) -> i32;
        }
        let mut s: Ps = std::mem::zeroed();
        let d = BeginPaint(h, &mut s);
        let q = s.rc;
        let (w, t) = ((q.r - q.l).max(1), (q.b - q.t).max(1));
        let m = CreateCompatibleDC(d);
        let b = CreateCompatibleBitmap(d, w, t);
        let o = SelectObject(m, b);
        SetWindowOrgEx(m, q.l, q.t, null_mut());
        let k = CreateSolidBrush(bgr(0x1b1e22));
        FillRect(m, &q, k);
        DeleteObject(k);
        self.draw_picture(h, m);
        {
            let a = Art::new(m);
            self.draw_note(h, m, &a);
            self.draw_bar(h, m, &a)
        }
        BitBlt(d, q.l, q.t, w, t, m, q.l, q.t, 0x00cc0020);
        SelectObject(m, o);
        DeleteObject(b);
        DeleteDC(m);
        EndPaint(h, &s);
    }
    unsafe fn draw_picture(&self, h: H, m: H) {
        let Ok(g) = self.p.lock() else { return };
        let Some(c) = &*g else { return };
        let r = place(h, c.w, c.h);
        let (w, t) = (r.r - r.l, r.b - r.t);
        SetStretchBltMode(m, if w == c.w { 3 } else { 4 });
        SetBrushOrgEx(m, 0, 0, null_mut());
        StretchBlt(m, r.l, r.t, w, t, c.dc, 0, 0, c.w, c.h, 0x00cc0020);
    }
    /// 知らせは下のほう、「相手の画面に入れない」わけは真ん中に
    unsafe fn draw_note(&self, h: H, m: H, a: &Art) {
        let (text, mid) = match &self.dark {
            Some(t) => (t, true),
            None => (&self.note, false),
        };
        if text.is_empty() {
            return;
        }
        let mut all = Rc::default();
        GetClientRect(h, &mut all);
        let mut t = Rc {
            r: (all.r - dp(100)).max(dp(120)),
            ..Rc::default()
        };
        SelectObject(m, font(14, 400));
        DrawTextW(m, w(text).as_ptr(), -1, &mut t, 0x410); // 大きさだけを測る
        let x = (all.r - t.r) / 2;
        let y = if mid {
            (all.b - t.b) / 2
        } else {
            all.b - t.b - dp(40)
        };
        let t = Rc {
            l: x,
            t: y,
            r: x + t.r,
            b: y + t.b,
        };
        let around = Rc {
            l: t.l - dp(18),
            t: t.t - dp(11),
            r: t.r + dp(18),
            b: t.b + dp(11),
        };
        a.slab(around, dp(12), 0x24292f, 238, Some(0x3b424a));
        a.say(t, text, 14, 400, 0xffffff, 1)
    }
    /// 絵の中の四角（左・上・幅・高さ）が変わったので、窓のその所を描き直してもらう
    pub(super) unsafe fn dirty(&self, h: H, [x, y, w, t]: [i32; 4]) {
        let Some((aw, ah)) = self.size() else { return };
        let r = place(h, aw, ah);
        let f =
            |p: i32, n: i32, lo: i32, hi: i32| lo + (p as i64 * (hi - lo) as i64 / n as i64) as i32;
        let q = Rc {
            l: f(x, aw, r.l, r.r) - 2,
            t: f(y, ah, r.t, r.b) - 2,
            r: f(x + w, aw, r.l, r.r) + 3,
            b: f(y + t, ah, r.t, r.b) + 3,
        };
        InvalidateRect(h, &q, 0);
    }
}
