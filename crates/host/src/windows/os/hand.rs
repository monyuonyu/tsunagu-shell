//! 操作（マウス・キー・文字）と、矢印の場所と形
use super::*;

/// サインインや UAC の画面の欄に打ち込む。改行は打たない（書きかけで決まってしまわないように）
pub fn typed(t: &str) {
    follow(true);
    Held::default().apply(In::Text(
        t.chars().filter(|c| !c.is_control()).take(300).collect(),
    ))
}

pub(crate) fn mouse(dx: i32, dy: i32, data: i32, fl: u32) -> Input {
    Input {
        ty: 0,
        u: Un {
            m: Mi {
                dx,
                dy,
                data: data as u32,
                fl,
                t: 0,
                ex: 0,
            },
        },
    }
}
pub(crate) fn kbd(vk: u16, sc: u16, fl: u32) -> Input {
    Input {
        ty: 1,
        u: Un {
            k: Ki {
                vk,
                sc,
                fl,
                t: 0,
                ex: 0,
            },
        },
    }
}
pub(crate) fn go(v: &[Input]) {
    unsafe {
        if !v.is_empty() {
            SendInput(v.len() as u32, v.as_ptr(), size_of::<Input>() as i32);
        }
    }
}
pub(crate) fn key(k: u16, d: bool) -> Input {
    let e = matches!(k, 0x21..=0x28 | 0x2c..=0x2e | 0x5b..=0x5d | 0x6f | 0x90 | 0xa3 | 0xa5);
    kbd(k, 0, e as u32 | if d { 0 } else { 2 })
}
pub(crate) const BT: [(u32, u32); 3] = [(2, 4), (8, 16), (32, 64)];
/// 押したままの物を覚えておき、切れたら全部離す
#[derive(Default)]
pub struct Held {
    k: Vec<u16>,
    b: [bool; 3],
    spot: Arc<Spot>,
}
impl Held {
    pub fn with(spot: Arc<Spot>) -> Self {
        let mut h = Held::default();
        h.spot = spot;
        h
    }
    pub fn apply(&mut self, i: In) {
        match i {
            In::Move(x, y) => {
                let m = |i| unsafe { GetSystemMetrics(i) };
                let mut r = self.spot.at();
                if r.2 == 0 {
                    r = (0, 0, m(0) as u32, m(1) as u32)
                } // 送る場所は、全部の画面を合わせた机の中での割合
                let f = |v: u16, at: i32, n: u32, from: i32, all: i32| {
                    let (v, all) = (
                        ((v as u32).min(n.max(1) - 1) as i32 + at - from) as i64,
                        all.max(1) as i64,
                    );
                    (v * 65536 / all + 32768 / all) as i32
                };
                go(&[mouse(
                    f(x, r.0, r.2, m(76), m(78)),
                    f(y, r.1, r.3, m(77), m(79)),
                    0,
                    0xc001,
                )])
            }
            In::Pick(k) => self.spot.want.store(k, SeqCst),
            In::Nudge(x, y) => go(&[mouse(x as i32, y as i32, 0, 0x2001)]),
            In::Button(b, d) => {
                let n = b as usize;
                if d != self.b[n] {
                    self.b[n] = d;
                    go(&[mouse(0, 0, 0, if d { BT[n].0 } else { BT[n].1 })])
                }
            }
            In::Wheel(x, y) => {
                if y != 0 {
                    go(&[mouse(0, 0, y as i32, 0x800)])
                }
                if x != 0 {
                    go(&[mouse(0, 0, x as i32, 0x1000)])
                }
            }
            In::Key(k, d) => {
                if !(1..=254).contains(&k) {
                    return;
                }
                if d {
                    if !self.k.contains(&k) {
                        if self.k.len() > 20 {
                            return;
                        }
                        self.k.push(k)
                    }
                } else {
                    let n = self.k.len();
                    self.k.retain(|x| *x != k);
                    if n == self.k.len() {
                        return;
                    }
                }
                go(&[key(k, d)])
            }
            In::Text(s) if LOCKED.load(SeqCst) && s.is_ascii() => {
                for c in s.encode_utf16() {
                    let k = unsafe { VkKeyScanW(c) };
                    if k == -1 {
                        continue;
                    }
                    let v = (k & 0xff) as u16;
                    let m: Vec<u16> = [(0x100, 0x10), (0x200, 0x11), (0x400, 0x12)]
                        .iter()
                        .filter(|x| k & x.0 != 0)
                        .map(|x| x.1)
                        .collect();
                    for x in &m {
                        go(&[key(*x, true)])
                    }
                    go(&[key(v, true), key(v, false)]);
                    for x in m.iter().rev() {
                        go(&[key(*x, false)])
                    }
                }
            } // サインインの画面（暗証番号など）は、キーとして打つ
            In::Text(s) => {
                let v: Vec<Input> = s
                    .encode_utf16()
                    .filter(|c| *c >= 32)
                    .flat_map(|c| [kbd(0, c, 4), kbd(0, c, 6)])
                    .collect();
                for c in v.chunks(200) {
                    go(c)
                }
            }
            In::Free => *self = Held::with(self.spot.clone()),
            _ => (),
        }
    }
}
/// 矢印の場所と形。形は、変わったときだけ
pub struct Pointer {
    cur: H,
    at: (i32, i32, bool),
    spot: Arc<Spot>,
}
impl Pointer {
    pub const HAVE: bool = true;
    pub fn new(spot: Arc<Spot>) -> Self {
        Pointer {
            spot,
            cur: 0,
            at: (-1, -1, false),
        }
    }
    pub fn poll(&mut self) -> Vec<Vec<u8>> {
        follow(false);
        let mut v = vec![];
        let mut c = Ci {
            sz: size_of::<Ci>() as u32,
            fl: 0,
            cur: 0,
            x: 0,
            y: 0,
        };
        if unsafe { GetCursorInfo(&mut c) } == 0 {
            return v;
        }
        let on = c.fl & 1 == 1 && c.cur != 0;
        if on && c.cur != self.cur {
            self.cur = c.cur;
            if let Some(a) = shape(c.cur) {
                v.push(tsunagu_net::arrow(&a))
            }
        }
        let r = self.spot.at();
        let (x, y) = (c.x - r.0, c.y - r.1);
        let at = (
            x,
            y,
            on && (r.2 == 0 || (0..r.2 as i32).contains(&x) && (0..r.3 as i32).contains(&y)),
        ); /* ほかの画面にいる間は、出さない */
        if at != self.at {
            self.at = at;
            v.push(tsunagu_net::cursor(at.0, at.1, at.2))
        }
        v
    }
}
pub(crate) fn bits(b: H) -> Option<(usize, usize, Vec<u8>)> {
    unsafe {
        let d = GetDC(0);
        let mut i: Bih = std::mem::zeroed();
        i.sz = 40;
        let mut r = None;
        if GetDIBits(d, b, 0, 0, null_mut(), (&raw mut i).cast(), 0) != 0 {
            let (w, h) = (i.w, i.h.abs());
            if (1..=256).contains(&w) && (1..=512).contains(&h) {
                let mut p = vec![0u8; (w * h * 4) as usize + 64];
                let mut i = [0u32; 32];
                i[..4].copy_from_slice(&[40, w as u32, -h as u32, 1 | 32 << 16]);
                if GetDIBits(d, b, 0, h as u32, p.as_mut_ptr(), i.as_mut_ptr().cast(), 0) == h {
                    p.truncate((w * h * 4) as usize);
                    r = Some((w as usize, h as usize, p))
                }
            }
        }
        ReleaseDC(0, d);
        r
    }
}
/// 形を RGBA に。色の付いた物はそのまま、白黒の物（文字の所の縦棒など、下の色を反転させる物）は、黒に白いふちを付ける
pub(crate) fn shape(c: H) -> Option<tsunagu_net::Arrow> {
    let mut i: Ii = unsafe { std::mem::zeroed() };
    if unsafe { GetIconInfo(c, &mut i) } == 0 {
        return None;
    }
    let (m, k) = (
        bits(i.mask),
        if i.color != 0 { bits(i.color) } else { None },
    );
    unsafe {
        if i.mask != 0 {
            DeleteObject(i.mask);
        }
        if i.color != 0 {
            DeleteObject(i.color);
        }
    }
    let (w, mh, m) = m?;
    let a = |hh: usize, px: Vec<u8>| {
        Some(tsunagu_net::Arrow {
            hx: i.hx as u16,
            hy: i.hy as u16,
            w: w as u16,
            h: hh as u16,
            px,
        })
    };
    if let Some((_, h, mut p)) = k {
        let none = p.chunks(4).all(|p| p[3] == 0);
        for (n, p) in p.chunks_mut(4).enumerate() {
            p.swap(0, 2);
            if none {
                p[3] = if m[n * 4] == 0 { 255 } else { 0 }
            }
        }
        return a(h, p);
    }
    let h = mh / 2;
    let at = |x: usize, y: usize| (m[(y * w + x) * 4] != 0, m[((y + h) * w + x) * 4] != 0);
    let mut p = vec![0; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            match at(x, y) {
                (false, false) | (true, true) => p[o + 3] = 255,
                (false, true) => p[o..o + 4].fill(255),
                _ => {
                    let near = (y.saturating_sub(1)..(y + 2).min(h)).any(|b| {
                        (x.saturating_sub(1)..(x + 2).min(w)).any(|a| at(a, b) == (true, true))
                    });
                    if near {
                        p[o..o + 4].fill(255)
                    }
                }
            }
        }
    }
    a(h, p)
}
impl Drop for Held {
    fn drop(&mut self) {
        for &k in &self.k {
            go(&[key(k, false)])
        }
        for n in 0..3 {
            if self.b[n] {
                go(&[mouse(0, 0, 0, BT[n].1)])
            }
        }
    }
}
