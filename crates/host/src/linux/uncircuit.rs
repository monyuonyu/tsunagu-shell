//! Linux: 届いた H.264 を、画像処理の回路で開く（libva を直接）。色と大きさの変換は CPU（変換の口が無い回路もあるため）。並びは libva 2.20 の定義で確かめた
use crate::{
    circuit::{api, put2, put4, Api, P, R},
    h264::{self, *},
};
use std::{ffi::c_int, os::fd::AsRawFd, ptr::null_mut};
const NONE: u32 = u32::MAX;
fn ck(r: c_int, w: &str) -> R<()> {
    if r == 0 {
        Ok(())
    } else {
        Err(format!("回路: {w} {r}"))
    }
}
pub struct Dec {
    d: P,
    _f: std::fs::File,
    cfg: u32,
    sps: Option<Sps>,
    pps: Option<Pps>,
    ctx: u32,
    surf: Vec<u32>,
    st: Store,
    last: Option<usize>,
    img: Option<[u8; 120]>,
}
unsafe impl Send for Dec {}
/// この機械で開けるか（1 度だけ調べる）
pub fn ready() -> bool {
    static Y: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *Y.get_or_init(|| {
        std::env::set_var("LIBVA_MESSAGING_LEVEL", "0");
        Dec::new().is_ok()
    })
}
impl Dec {
    pub fn new() -> R<Dec> {
        crate::circuit::each(Dec::on)
    }
    fn on(f: std::fs::File) -> R<Dec> {
        let a = api().ok_or("回路の窓口（libva）がありません")?;
        unsafe {
            let d = (a.vaGetDisplayDRM)(f.as_raw_fd());
            if d.is_null() {
                return Err("回路と話せません".into());
            }
            let (mut x, mut y) = (0, 0);
            if let Err(e) = ck((a.vaInitialize)(d, &mut x, &mut y), "始め") {
                (a.vaTerminate)(d);
                return Err(e);
            }
            let mut e = Dec {
                d,
                _f: f,
                cfg: NONE,
                sps: None,
                pps: None,
                ctx: NONE,
                surf: vec![],
                st: Store::default(),
                last: None,
                img: None,
            };
            let mut at = [[0u32, 1]];
            ck(
                (a.vaCreateConfig)(d, 7, 1, at.as_mut_ptr(), 1, &mut e.cfg),
                "開く口",
            )?;
            Ok(e)
        }
    }
    fn tidy(&mut self, a: &Api) {
        unsafe {
            if let Some(m) = self.img.take() {
                (a.vaDestroyImage)(self.d, u32::from_le_bytes(m[..4].try_into().unwrap()));
            }
            if self.ctx != NONE {
                (a.vaDestroyContext)(self.d, self.ctx);
                self.ctx = NONE
            }
            if !self.surf.is_empty() {
                (a.vaDestroySurfaces)(self.d, self.surf.as_mut_ptr(), self.surf.len() as i32);
                self.surf.clear()
            }
        }
        self.last = None;
        self.st = Store::default()
    }
    /// 1 枚分（Annex B）を開く。絵はまだ取り出さない
    pub fn one(&mut self, v: &[u8]) -> R<()> {
        let a = api().unwrap();
        let odd = || "この形の動画には対応していません".to_string();
        let mut sl: Vec<(&[u8], Slice)> = vec![];
        for u in h264::units(v) {
            match u[0] & 31 {
                7 => {
                    let s = h264::sps(u).ok_or_else(odd)?;
                    if self.sps != Some(s) {
                        self.tidy(a);
                        self.sps = Some(s);
                        let n = s.refs as usize + 2;
                        let (w, h) = (s.mw * 16, s.mh * 16);
                        let mut f = vec![NONE; n];
                        unsafe {
                            ck(
                                (a.vaCreateSurfaces)(
                                    self.d,
                                    1,
                                    w,
                                    h,
                                    f.as_mut_ptr(),
                                    n as u32,
                                    null_mut(),
                                    0,
                                ),
                                "絵の置き場",
                            )?;
                            self.surf = f;
                            ck(
                                (a.vaCreateContext)(
                                    self.d,
                                    self.cfg,
                                    w as i32,
                                    h as i32,
                                    1,
                                    self.surf.as_mut_ptr(),
                                    n as i32,
                                    &mut self.ctx,
                                ),
                                "用意",
                            )?
                        }
                    }
                }
                8 => self.pps = Some(h264::pps(u).ok_or_else(odd)?),
                1 | 5 => {
                    let (Some(s), Some(p)) = (&self.sps, &self.pps) else {
                        return Err("頭がまだ届いていません".into());
                    };
                    sl.push((u, h264::slice(u, s, p).ok_or_else(odd)?))
                }
                2..=4 => return Err(odd()),
                _ => (),
            }
        }
        let (Some(s), Some(p)) = (self.sps, self.pps) else {
            return Err("頭がまだ届いていません".into());
        };
        let Some(h) = sl.first().map(|x| x.1.clone()) else {
            return Err("絵が入っていません".into());
        };
        if sl
            .iter()
            .any(|x| (x.1.fnum, x.1.idr, x.1.isref) != (h.fnum, h.idr, h.isref))
        {
            return Err(odd());
        }
        let poc = self.st.begin(&s, &h).ok_or("前の絵が足りません")?;
        let cur = (0..self.surf.len())
            .find(|i| self.st.v.iter().all(|p| p.surf != *i) && self.last != Some(*i))
            .or_else(|| (0..self.surf.len()).find(|i| self.st.v.iter().all(|p| p.surf != *i)))
            .ok_or("絵の置き場が足りません")?;
        let pic = |b: &mut [u8], i: usize, id: u32, n: u32, fl: u32, poc: i32| {
            for (k, v) in [id, n, fl, poc as u32, poc as u32].iter().enumerate() {
                put4(b, i + k * 4, *v)
            }
        };
        let mut pp = vec![0u8; 672];
        pic(
            &mut pp,
            0,
            self.surf[cur],
            h.fnum,
            if h.isref { 8 } else { 0 },
            poc,
        );
        for i in 0..16 {
            match self.st.v.get(i) {
                Some(r) => pic(&mut pp, 36 + i * 36, self.surf[r.surf], r.fnum, 8, r.poc),
                None => pic(&mut pp, 36 + i * 36, NONE, 0, 1, 0),
            }
        }
        put2(&mut pp, 612, s.mw as usize - 1);
        put2(&mut pp, 614, s.mh as usize - 1);
        pp[618] = s.refs as u8;
        put4(
            &mut pp,
            620,
            1 | (s.gaps as u32) << 3
                | 1 << 4
                | (s.d8 as u32) << 6
                | ((s.mw * s.mh > 1620) as u32) << 7
                | (s.fbits - 4) << 8
                | s.poc << 12
                | s.pbits.saturating_sub(4) << 14,
        );
        for (i, v) in [p.qp, p.qs, p.cq, p.cq2].iter().enumerate() {
            pp[628 + i] = *v as i8 as u8
        }
        put4(
            &mut pp,
            632,
            p.cabac as u32
                | (p.t8 as u32) << 4
                | (p.cons as u32) << 6
                | (p.order as u32) << 7
                | (p.deb as u32) << 8
                | (p.red as u32) << 9
                | (h.isref as u32) << 10,
        );
        put2(&mut pp, 636, h.fnum as usize);
        let iq = vec![16u8; 240];
        let mut ids: Vec<u32> = vec![];
        let mut mk = |k: c_int, v: &[u8]| -> R<()> {
            let mut id = 0;
            ck(
                unsafe {
                    (a.vaCreateBuffer)(
                        self.d,
                        self.ctx,
                        k,
                        v.len() as u32,
                        1,
                        v.as_ptr().cast(),
                        &mut id,
                    )
                },
                "頼みを作る",
            )?;
            ids.push(id);
            Ok(())
        };
        let r = (|| {
            mk(0, &pp)?;
            mk(1, &iq)?;
            for (u, h) in &sl {
                let mut b = vec![0u8; 3128];
                put4(&mut b, 0, u.len() as u32);
                put2(&mut b, 12, h.at);
                put2(&mut b, 14, h.first as usize);
                b[16] = if h.p { 0 } else { 2 };
                b[18] = h.l0 as u8;
                b[20] = h.cabac as u8;
                b[21] = h.qp as i8 as u8;
                b[22] = h.deb as u8;
                b[23] = h.a as i8 as u8;
                b[24] = h.b as i8 as u8;
                for i in 0..64 {
                    pic(&mut b, 28 + i * 36, NONE, 0, 1, 0)
                }
                if h.p {
                    let l = self.st.list(&s, h).ok_or("前の絵が足りません")?;
                    for (i, r) in l.iter().enumerate() {
                        pic(&mut b, 28 + i * 36, self.surf[r.surf], r.fnum, 8, r.poc)
                    }
                }
                mk(4, &b)?;
                mk(5, u)?;
            }
            Ok(())
        })();
        let r = r.and_then(|_: ()| unsafe {
            ck(
                (a.vaBeginPicture)(self.d, self.ctx, self.surf[cur]),
                "始める",
            )?;
            ck(
                (a.vaRenderPicture)(self.d, self.ctx, ids.as_mut_ptr(), ids.len() as i32),
                "頼む",
            )?;
            ck((a.vaEndPicture)(self.d, self.ctx), "動かす")?;
            ck((a.vaSyncSurface)(self.d, self.surf[cur]), "待つ")
        });
        for i in ids {
            unsafe {
                (a.vaDestroyBuffer)(self.d, i);
            }
        }
        r?;
        self.st.end(
            &s,
            &h,
            Pic {
                surf: cur,
                fnum: h.fnum,
                poc,
            },
        );
        self.last = Some(cur);
        Ok(())
    }
    /// いちばん新しい絵を、(w, h) に合わせて渡す（BGRX、すき間なし）
    pub fn take(&mut self, w: usize, h: usize) -> R<Vec<u8>> {
        let a = api().unwrap();
        let (Some(l), Some(s)) = (self.last, self.sps) else {
            return Err("まだ絵がありません".into());
        };
        if w == 0 || h == 0 {
            return Err("大きさが 0 です".into());
        }
        let (mw, mh) = (s.mw * 16, s.mh * 16);
        let g = |m: &[u8; 120], i: usize| u32::from_le_bytes(m[i..i + 4].try_into().unwrap());
        unsafe {
            if self.img.is_none() {
                let mut fm = [0u8; 48];
                for (i, v) in [0x3231564eu32, 1, 12].iter().enumerate() {
                    put4(&mut fm, i * 4, *v)
                }
                let mut m = [0u8; 120];
                ck(
                    (a.vaCreateImage)(
                        self.d,
                        fm.as_mut_ptr(),
                        mw as i32,
                        mh as i32,
                        m.as_mut_ptr(),
                    ),
                    "絵の入れ物",
                )?;
                self.img = Some(m)
            }
            let m = self.img.as_ref().unwrap();
            ck(
                (a.vaGetImage)(self.d, self.surf[l], 0, 0, mw, mh, g(m, 0)),
                "取り出す",
            )?;
            let mut p = null_mut();
            ck((a.vaMapBuffer)(self.d, g(m, 52), &mut p), "取り出す")?;
            let (py, pc, oy, oc) = (
                g(m, 68) as usize,
                g(m, 72) as usize,
                g(m, 80) as usize,
                g(m, 84) as usize,
            );
            let v = bgrx(
                std::slice::from_raw_parts(p.cast::<u8>().add(oy), py * mh as usize),
                py,
                std::slice::from_raw_parts(p.cast::<u8>().add(oc), pc * mh as usize / 2),
                pc,
                s.crop,
                (w, h),
            );
            (a.vaUnmapBuffer)(self.d, g(m, 52));
            Ok(v)
        }
    }
}
impl Drop for Dec {
    fn drop(&mut self) {
        let Some(a) = api() else { return };
        self.tidy(a);
        unsafe {
            if self.cfg != NONE {
                (a.vaDestroyConfig)(self.d, self.cfg);
            }
            (a.vaTerminate)(self.d);
        }
    }
}
/// 明るさと色（709・16〜235）を BGRX に。crop の所を (w, h) に合わせる。大きさが違うときは、隣との間を直線でならす。手分けして 1 行ずつ
pub fn bgrx(
    y: &[u8],
    py: usize,
    c: &[u8],
    pc: usize,
    (cx, cy, cw, ch): (u32, u32, u32, u32),
    (w, h): (usize, usize),
) -> Vec<u8> {
    let (cx, cy, cw, ch) = (cx as usize, cy as usize, cw as usize, ch as usize);
    let mh = ch.div_ceil(2);
    let r = Row {
        cw,
        same: w == cw && cw % 2 == 0,
        xs: (0..w).map(|i| spot(i, w, cw, false)).collect(),
        xc: (0..w).map(|i| spot(i, w, cw, true)).collect(),
    };
    let n = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4);
    let part = h.div_ceil(n);
    let mut o = vec![255u8; w * h * 4];
    std::thread::scope(|s| {
        for (k, o) in o.chunks_mut(part * w * 4).enumerate() {
            let r = &r;
            s.spawn(move || {
                let mut t = Tmp {
                    l: vec![0; cw + 1],
                    q: vec![0; cw + 4],
                    y: vec![0; w],
                    u: vec![0; w + 2],
                    v: vec![0; w + 2],
                };
                for (j, o) in o.chunks_exact_mut(w * 4).enumerate() {
                    let j = k * part + j;
                    let (y0, fy) = spot(j, h, ch, false);
                    let (c0, fc) = spot(j, h, ch, true);
                    let (y0, c0) = (y0 as usize, c0 as usize);
                    let l = |i: usize| &y[(cy + i.min(ch - 1)) * py + cx..][..cw];
                    let q =
                        |i: usize| &c[(cy / 2 + i.min(mh - 1)) * pc + cx..][..cw.div_ceil(2) * 2];
                    let a = (l(y0), l(y0 + 1), fy, q(c0), q(c0 + 1), fc);
                    #[cfg(target_arch = "x86_64")]
                    if std::is_x86_feature_detected!("avx2") {
                        unsafe { row_fast(r, a, &mut t, o) }
                        continue;
                    }
                    row(r, a, &mut t, o)
                }
            });
        }
    });
    o
}
/// 出す側の i 番目が、元の何番目と次の間のどこか（256 分の 1）。half は、縦横とも半分の「色」の側
fn spot(i: usize, o: usize, n: usize, half: bool) -> (u32, u16) {
    let p = (((2 * i + 1) * n * 128) / o) as i64 - 128;
    let (p, n) = if half {
        ((p - 128) / 2, n.div_ceil(2))
    } else {
        (p, n)
    };
    let p = p.clamp(0, (n as i64 - 1) * 256) as usize;
    ((p >> 8) as u32, (p & 255) as u16)
}
struct Row {
    cw: usize,
    same: bool,
    xs: Vec<(u32, u16)>,
    xc: Vec<(u32, u16)>,
}
struct Tmp {
    l: Vec<u8>,
    q: Vec<u8>,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}
type Src<'a> = (&'a [u8], &'a [u8], u16, &'a [u8], &'a [u8], u16);
/// 同じ計算を、まとめて計算する命令で
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn row_fast(r: &Row, a: Src, t: &mut Tmp, o: &mut [u8]) {
    row(r, a, t, o)
}
#[inline(always)]
fn mix(o: &mut [u8], a: &[u8], b: &[u8], f: u16) {
    if f == 0 {
        o.copy_from_slice(a);
        return;
    }
    let n = o.len();
    let (a, b) = (&a[..n], &b[..n]);
    for i in 0..n {
        o[i] = ((a[i] as u16 * (256 - f) + b[i] as u16 * f + 128) >> 8) as u8
    }
}
#[inline(always)]
fn row(r: &Row, (ya, yb, fy, ca, cb, fc): Src, t: &mut Tmp, o: &mut [u8]) {
    let (cw, w) = (r.cw, r.xs.len());
    let m = cw.div_ceil(2);
    mix(&mut t.l[..cw], ya, yb, fy);
    mix(&mut t.q[..m * 2], ca, cb, fc);
    t.l[cw] = t.l[cw - 1];
    t.q[m * 2] = t.q[m * 2 - 2];
    t.q[m * 2 + 1] = t.q[m * 2 - 1];
    if r.same {
        t.y.copy_from_slice(&t.l[..w]);
        let q = &t.q[..m * 2 + 2];
        (t.u[0], t.v[0]) = (q[0], q[1]);
        for (o, k) in [(&mut t.u, 0), (&mut t.v, 1)] {
            for (o, c) in o[1..1 + m * 2]
                .chunks_exact_mut(2)
                .zip(q.windows(4).step_by(2))
            {
                let (a, b) = (c[k] as u16, c[k + 2] as u16);
                o[0] = ((a * 3 + b + 2) >> 2) as u8;
                o[1] = ((a + b * 3 + 2) >> 2) as u8
            }
        }
    } else {
        let f = |a: u8, b: u8, f: u16| ((a as u16 * (256 - f) + b as u16 * f + 128) >> 8) as u8;
        for (o, &(x, k)) in t.y.iter_mut().zip(&r.xs) {
            let p = &t.l[x as usize..][..2];
            *o = f(p[0], p[1], k)
        }
        for ((u, v), &(x, k)) in t.u.iter_mut().zip(&mut t.v).zip(&r.xc) {
            let p = &t.q[x as usize * 2..][..4];
            *u = f(p[0], p[2], k);
            *v = f(p[1], p[3], k)
        }
    }
    let (y, u, v) = (&t.y[..w], &t.u[..w], &t.v[..w]);
    let o: &mut [[u8; 4]] = unsafe { std::slice::from_raw_parts_mut(o.as_mut_ptr().cast(), w) };
    for i in 0..w {
        let (y, u, v) = (
            (y[i] as i32 - 16) * 298 + 128,
            u[i] as i32 - 128,
            v[i] as i32 - 128,
        );
        let f = |x: i32| (x >> 8).clamp(0, 255) as u32;
        o[i] = (f(y + 541 * u) | f(y - 55 * u - 136 * v) << 8 | f(y + 459 * v) << 16 | 0xff00_0000)
            .to_le_bytes()
    }
}
