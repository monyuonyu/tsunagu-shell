//! キーとマウス・帯の道具・手元のクリップボードを渡す所
use super::*;

/// 渡すファイルを選んでもらう。取りやめたら空
fn choose(h: H) -> Vec<PathBuf> {
    let mut b = vec![0u16; 32768];
    let t = w("相手に渡すファイル");
    let mut o: Ofn = unsafe { std::mem::zeroed() };
    o.sz = size_of::<Ofn>() as u32;
    o.own = h;
    o.file = b.as_mut_ptr();
    o.max = 32768;
    o.title = t.as_ptr();
    o.fl = 0x0008_1a0c;
    if unsafe { GetOpenFileNameW(&mut o) } == 0 {
        #[link(name = "comdlg32")]
        extern "system" {
            fn CommDlgExtendedError() -> u32;
        }
        if unsafe { CommDlgExtendedError() } != 0 {
            let m = "一度に選べる数を超えたか、窓を出せませんでした。フォルダーごと、この窓へ引きずって入れてください";
            unsafe { MessageBoxW(h, w(m).as_ptr(), w("tsh").as_ptr(), 0x30) };
        }
        return vec![];
    }
    let v: Vec<String> = b
        .split(|c| *c == 0)
        .take_while(|x| !x.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    if v.len() == 1 {
        vec![PathBuf::from(&v[0])]
    } else {
        v[1..].iter().map(|f| Path::new(&v[0]).join(f)).collect()
    }
}
/// 帯やメニューで選ばれた道具を使う。中で別の窓（ファイルを選ぶ窓）を出すことがあるので、View は借りたままにしない
pub(super) fn tool(h: H, t: Tool) {
    let Some(v) = view(h) else { return };
    v.bar = None;
    unsafe { InvalidateRect(h, null_mut(), 0) };
    match t {
        Tool::Full => v.fullscreen(h),
        Tool::Sound => v.sound(h),
        Tool::Pane(k) => v.l.pick(k),
        Tool::Win => {
            v.l.key(91, true);
            v.l.key(91, false)
        }
        Tool::Tab => {
            v.l.key(18, true);
            v.l.key(9, true);
            v.l.key(9, false);
            v.l.key(18, false)
        }
        Tool::File => {
            let f = choose(h);
            if let (false, Some(v)) = (f.is_empty(), view(h)) {
                let _ = v.l.job.send(Job::Files(f, false));
            }
        }
        Tool::Cut => unsafe {
            PostMessageW(h, 0x10, 0, 0);
        },
    }
}
impl View {
    fn ctrl(&self) -> bool {
        self.downs.contains(&17) || unsafe { GetKeyState(17) } < 0
    }
    fn alt(&self) -> bool {
        self.downs.contains(&18) || unsafe { GetKeyState(18) } < 0
    }
    /// 相手のキーを押す・離す。押していない物は離さない
    pub(super) fn key(&mut self, k: u16, d: bool) {
        if d {
            if !self.downs.contains(&k) {
                self.downs.push(k)
            }
        } else {
            if !self.downs.contains(&k) {
                return;
            }
            self.downs.retain(|x| *x != k)
        }
        self.l.key(k, d)
    }
    /// 押したままの物を、全部離す
    pub(super) fn free(&mut self) {
        for k in std::mem::take(&mut self.downs) {
            self.l.key(k, false)
        }
        for b in 0..3 {
            if std::mem::take(&mut self.held[b]) {
                self.l.button(b as u8, false)
            }
        }
    }
    /// 矢印の場所を伝える
    pub(super) fn point(&mut self, h: H, l: isize) {
        let Some((a, b)) = self.size() else { return };
        let r = place(h, a, b);
        let (x, y) = ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32);
        let f = |v: i32, lo: i32, hi: i32, n: i32| {
            ((v - lo) as i64 * n as i64 / (hi - lo).max(1) as i64).clamp(0, n as i64 - 1) as u16
        };
        let p = (f(x, r.l, r.r, a), f(y, r.t, r.b, b));
        if p != self.at {
            self.at = p;
            self.l.mouse(p.0, p.1)
        }
    }
    /// マウスのボタン（0 左・1 右・2 中）。押す前に、場所を必ず伝え直す（画面を切り替えたあとは、同じ場所でも相手の矢印は前の画面にいる）
    pub(super) fn button(&mut self, h: H, l: isize, b: usize, d: bool) {
        if d {
            self.at = (u16::MAX, 0)
        }
        self.point(h, l);
        if self.held[b] != d {
            self.held[b] = d;
            self.l.button(b as u8, d)
        }
        unsafe {
            if d {
                SetCapture(h);
            } else if self.held == [false; 3] {
                ReleaseCapture();
            }
        }
    }
    pub(super) fn sound(&mut self, h: H) {
        let Ok(mut g) = self.song.lock() else { return };
        let on = g.is_none();
        *g = if on { Player::new() } else { None };
        let ok = g.is_some();
        drop(g);
        self.l.can(CAN_WAVE, ok);
        self.tip(
            h,
            if ok {
                "音を鳴らします（Ctrl＋Alt＋M で止める）"
            } else if on {
                "この機械では音を鳴らせません"
            } else {
                "音を止めました"
            },
        )
    }
    /// 手元のクリップボードを相手に入れてから貼る。変わっていなければ false（そのまま相手の Ctrl＋V）
    fn paste(&mut self, h: H) -> bool {
        let s = board::seq();
        if s == self.known || Some(s) == self.giving {
            return false;
        }
        let job = match board::take(h) {
            Got::Text(t) if t.is_empty() => return false,
            Got::Text(t) if t.len() > CLIP => {
                self.tip(h, "長すぎて送れません（約 8 万字まで）");
                return true;
            }
            Got::Text(t) => Job::Text(t),
            Got::Files(v) => Job::Files(v, true),
            Got::Image(p) => Job::Image(p),
            Got::Busy => {
                self.tip(
                    h,
                    "手元のクリップボードを、ほかのソフトが使っています。もう一度押してください",
                );
                return true;
            }
            Got::Other | Got::No => return false,
        };
        self.giving = Some(s); // 入れ終えたと分かってから known にする。だめだったら、次の Ctrl＋V でもう一度渡す
        for k in [17, 16] {
            self.key(k, false)
        }
        let _ = self.l.job.send(job);
        true
    }
    /// 手元の近道（全画面・画面の切り替え・音）なら、使って true
    fn shortcut(&mut self, h: H, k: u16) -> bool {
        let pane = if unsafe { GetKeyState(0xa4) } < 0 {
            line::which(k, self.scr.1) // 右の Alt は数えない（AltGr で { などを打つ鍵盤がある）
        } else {
            None
        };
        if pane.is_none() && k != 13 && k != 77 {
            return false;
        }
        self.free();
        match pane {
            Some(p) => self.l.pick(p),
            None if k == 13 => self.fullscreen(h),
            None => self.sound(h),
        }
        true
    }
    /// キーが押された。true なら、相手に送ったか手元で使った。false なら Windows に任せる
    pub(super) fn press(&mut self, h: H, k: u16, again: bool) -> bool {
        let modk = matches!(k, 16..=18);
        if matches!(k, 25 | 28 | 29 | 91 | 92 | 229 | 0xf0..=0xf4) {
            return false;
        }
        let (c, a) = (self.ctrl(), self.alt());
        if c && a && !again && self.shortcut(h, k) {
            return true;
        }
        // ふつうの字は WM_CHAR で（日本語入力も手元で済ませる）
        let letter = matches!(k, 0x20 | 0x30..=0x39 | 0x41..=0x5a | 0x60..=0x6f | 0xba..=0xc0 | 0xdb..=0xdf | 0xe1 | 0xe2);
        if !modk && !c && !a && letter {
            return false;
        }
        if again {
            // 相手に押してある物だけを、繰り返す。手元の近道に使ったキーや、ほかの窓で押し始めたキーは送らない（離した合図を出せない）
            if !modk && self.downs.contains(&k) {
                self.l.key(k, false);
                self.l.key(k, true)
            }
            return true;
        }
        if !modk {
            for (m, on) in [(17, c), (18, a)] {
                if on && !self.downs.contains(&m) {
                    self.key(m, true)
                }
            }
        }
        if c && !a {
            if k == 86 && self.paste(h) {
                return true;
            }
            if k == 67 || k == 88 {
                let (x, y) = channel();
                let _ = self.l.job.send(Job::Copy(x));
                let _ = y.recv_timeout(Duration::from_millis(300));
            }
        }
        self.key(k, true);
        true
    }
    /// ふつうの字（日本語入力で決まった字も）。絵文字などは 2 回に分かれて来る
    pub(super) fn letter(&mut self, c: u16) {
        if self.ctrl() || self.alt() || c < 32 || c == 127 {
            return;
        }
        let s = match c {
            0xd800..0xdc00 => {
                self.high = c;
                return;
            }
            0xdc00..0xe000 => vec![std::mem::take(&mut self.high), c],
            _ => vec![c],
        };
        self.l.text(&String::from_utf16_lossy(&s))
    }
    pub(super) fn fullscreen(&mut self, h: H) {
        unsafe {
            match self.full.take() {
                None => {
                    let mut p: Wp = std::mem::zeroed();
                    p.len = size_of::<Wp>() as u32;
                    GetWindowPlacement(h, &mut p);
                    let mut i: Mi = std::mem::zeroed();
                    i.sz = size_of::<Mi>() as u32;
                    GetMonitorInfoW(MonitorFromWindow(h, 2), &mut i);
                    let s = GetWindowLongPtrW(h, -16);
                    self.full = Some((s, p));
                    SetWindowLongPtrW(h, -16, s & !0x00cf0000);
                    SetWindowPos(
                        h,
                        0,
                        i.mon.l,
                        i.mon.t,
                        i.mon.r - i.mon.l,
                        i.mon.b - i.mon.t,
                        0x20,
                    )
                }
                Some((s, p)) => {
                    SetWindowLongPtrW(h, -16, s);
                    SetWindowPlacement(h, &p);
                    SetWindowPos(h, 0, 0, 0, 0, 0, 0x27)
                }
            };
        }
    }
}
