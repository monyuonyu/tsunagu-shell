//! Windows: 届いた動画（H.264・H.265、1 枚ずつの Annex B）を、画像処理の回路で開く（Media Foundation）。色と大きさの変換も GPU で行い、できた絵（BGRX）だけを受け取る
use crate::{gpu::*, late::*};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use tsunagu_net::{CAN_H264, CAN_HEVC};
const DEC: Guid = g(0xd6c02d4b, 0x6833, 0x45b4, 0x971a05a4b04bab91);
const DXBUF: Guid = g(0xe7174cfa, 0x1c9e, 0x48b1, 0x8866626226bfc258);
const AWARE: Guid = g(0x206b4fc8, 0xfcf9, 0x4c51, 0xafe39764369e33a0);
const APER: Guid = g(0xd7388766, 0x18fe, 0x48c6, 0xa177ee894867c8c4);
#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(p: P, f: u32) -> Hr;
    fn CoTaskMemFree(p: P);
}
unsafe fn list(hevc: bool) -> Vec<C> {
    CoInitializeEx(null_mut(), 0);
    if MFStartup(0x20070, 1) < 0 {
        return vec![];
    }
    let i = [VIDEO, if hevc { HEVC } else { H264 }];
    let (mut a, mut n) = (null_mut(), 0);
    if MFTEnumEx(DEC, 0x41, &i, null(), &mut a, &mut n) < 0 || a.is_null() {
        return vec![];
    }
    let l = (0..n as usize).map(|k| C(*a.add(k))).collect();
    CoTaskMemFree(a.cast());
    l
}
/// この機械で開けそうな種類（CAN_H264・CAN_HEVC）。本当に開けるかは、1 枚目で分かる
pub fn kinds() -> u8 {
    unsafe {
        list(false).is_empty().then_some(0).unwrap_or(CAN_H264)
            | list(true).is_empty().then_some(0).unwrap_or(CAN_HEVC)
    }
}
pub struct Dec {
    _act: Live,
    mft: C,
    _man: C,
    g: Gpu,
    out: (usize, usize),
    turn: Option<Turn>,
    n: i64,
    dry: u32,
    pub hevc: bool,
}
unsafe impl Send for Dec {}
/// 色と大きさの変換。入ってくる絵の大きさが変わるたびに作り直す
struct Turn {
    en: C,
    vp: C,
    view: C,
    tex: C,
    read: C,
    seen: Vec<(P, u32, C, C)>,
}
impl Dec {
    pub fn size(&self) -> (usize, usize) {
        self.out
    }
    /// 開いた絵は (w, h) に伸ばして渡す
    pub fn new(hevc: bool, (w, h): (usize, usize)) -> R<Dec> {
        unsafe {
            let act = list(hevc)
                .into_iter()
                .next()
                .map(Live)
                .ok_or("動画を開く部品がありません")?;
            let g = Gpu::new((0, 0))?;
            g.turns()?;
            let mut m = null_mut();
            let r = call!(act.0 .0, 33, fn(*const Guid, *mut P) -> Hr, &MFT, &mut m);
            let mft = got(r, m, "動画を開く部品")?;
            let mut a = null_mut();
            let r = call!(mft.0, 8, fn(*mut P) -> Hr, &mut a);
            let a = got(r, a, "性質")?;
            let mut k = 0u32;
            call!(a.0, 7, fn(*const Guid, *mut u32) -> Hr, &AWARE, &mut k);
            if k == 0 {
                return Err("回路で開けない部品です".into());
            }
            a.u32(&LOWLAT, 1);
            let (mut t, mut m) = (0, null_mut());
            let r = MFCreateDXGIDeviceManager(&mut t, &mut m);
            let man = got(r, m, "GPU の係")?;
            ck(call!(man.0, 7, fn(P, u32) -> Hr, g.dev.0, t), "GPU の係")?;
            ck(
                call!(mft.0, 23, fn(u32, usize) -> Hr, 2, man.0 as usize),
                "GPU を渡す",
            )?;
            let mut t = null_mut();
            let r = MFCreateMediaType(&mut t);
            let t = got(r, t, "形")?;
            t.id(&MAJOR, &VIDEO);
            t.id(&SUB, if hevc { &HEVC } else { &H264 });
            t.u64(&SIZE, w as u32, h as u32);
            t.u64(&RATE, 60, 1);
            t.u32(&LACE, 2);
            ck(
                call!(mft.0, 15, fn(u32, P, u32) -> Hr, 0, t.0, 0),
                "入れる形",
            )?;
            let mut d = Dec {
                _act: act,
                mft,
                _man: man,
                g,
                out: (w, h),
                turn: None,
                n: 0,
                dry: 0,
                hevc,
            };
            d.shape()?;
            for m in [0x1000_0000, 0x1000_0003] {
                ck(call!(d.mft.0, 23, fn(u32, usize) -> Hr, m, 0), "始め")?;
            }
            Ok(d)
        }
    }
    /// 出口を NV12 に決める
    unsafe fn shape(&mut self) -> R<()> {
        self.turn = None;
        for i in 0..32 {
            let mut t = null_mut();
            let r = call!(self.mft.0, 14, fn(u32, u32, *mut P) -> Hr, 0, i, &mut t);
            let t = got(r, t, "出す形")?;
            let mut s = NV12;
            call!(t.0, 10, fn(*const Guid, *mut Guid) -> Hr, &SUB, &mut s);
            if s == NV12 {
                ck(
                    call!(self.mft.0, 16, fn(u32, P, u32) -> Hr, 0, t.0, 0),
                    "出す形",
                )?;
                let mut i = [0u32; 3];
                ck(
                    call!(self.mft.0, 7, fn(u32, *mut u32) -> Hr, 0, i.as_mut_ptr()),
                    "出口",
                )?;
                if i[0] & 0x100 == 0 {
                    return Err("GPU の中で開けません".into());
                }
                return Ok(());
            }
        }
        Err("NV12 で出せません".into())
    }
    /// いまの出口の絵のうち、見せる所（16 の倍数にそろえた余りを除く）と、全体の大きさ
    unsafe fn area(&self) -> R<(Rect, u32, u32)> {
        let mut t = null_mut();
        let r = call!(self.mft.0, 18, fn(u32, *mut P) -> Hr, 0, &mut t);
        let t = got(r, t, "出た形")?;
        let mut z = 0u64;
        ck(
            call!(t.0, 8, fn(*const Guid, *mut u64) -> Hr, &SIZE, &mut z),
            "出た形",
        )?;
        let (w, h) = ((z >> 32) as u32, z as u32);
        let mut a = [0u32; 4];
        let mut n = 0;
        let y = call!(
            t.0,
            15,
            fn(*const Guid, *mut u32, u32, *mut u32) -> Hr,
            &APER,
            a.as_mut_ptr(),
            16,
            &mut n
        ) >= 0
            && a[2] > 0
            && a[3] > 0;
        let (x, y0, aw, ah) = if y {
            (a[0] >> 16, a[1] >> 16, a[2], a[3])
        } else {
            (0, 0, w, h)
        };
        Ok((
            Rect {
                l: x as i32,
                t: y0 as i32,
                r: (x + aw).min(w) as i32,
                b: (y0 + ah).min(h) as i32,
            },
            w,
            h,
        ))
    }
    /// 1 枚。開けたら、絵の先頭・1 行のバイト数を f に渡して true。まだ出てこなければ false
    pub fn one(&mut self, d: &[u8], f: impl FnOnce(*const u8, usize)) -> R<bool> {
        unsafe {
            let mut b = null_mut();
            let r = MFCreateMemoryBuffer(d.len() as u32, &mut b);
            let b = got(r, b, "箱")?;
            let mut p = null_mut::<u8>();
            ck(
                call!(
                    b.0,
                    3,
                    fn(*mut *mut u8, *mut u32, *mut u32) -> Hr,
                    &mut p,
                    null_mut(),
                    null_mut()
                ),
                "箱",
            )?;
            std::ptr::copy_nonoverlapping(d.as_ptr(), p, d.len());
            call!(b.0, 4, fn() -> Hr);
            call!(b.0, 6, fn(u32) -> Hr, d.len() as u32);
            let mut s = null_mut();
            let r = MFCreateSample(&mut s);
            let s = got(r, s, "箱")?;
            call!(s.0, 42, fn(P) -> Hr, b.0);
            call!(s.0, 36, fn(i64) -> Hr, self.n * 166_667);
            call!(s.0, 38, fn(i64) -> Hr, 166_667);
            self.n += 1;
            ck(
                call!(self.mft.0, 24, fn(u32, P, u32) -> Hr, 0, s.0, 0),
                "入れる",
            )?;
            let mut last = None;
            let mut turns = 0;
            loop {
                let mut o = Ob {
                    id: 0,
                    s: null_mut(),
                    st: 0,
                    ev: null_mut(),
                };
                let mut st = 0;
                let r = call!(
                    self.mft.0,
                    25,
                    fn(u32, u32, *mut Ob, *mut u32) -> Hr,
                    0,
                    1,
                    &mut o,
                    &mut st
                );
                let (_e, s) = (C(o.ev), C(o.s));
                match r as u32 {
                    0xc00d6d72 => break,
                    0xc00d6d61 => {
                        turns += 1;
                        if turns > 4 {
                            return Err("形が決まりません".into());
                        }
                        self.shape()?
                    }
                    _ => {
                        ck(r, "開く")?;
                        if !s.0.is_null() {
                            last = Some(s)
                        }
                    }
                }
            } // 2 枚出たら、新しい方だけ
            let Some(s) = last else {
                self.dry += 1;
                return if self.dry >= 6 {
                    Err("入れても絵が出てきません".into())
                } else {
                    Ok(false)
                };
            };
            self.dry = 0;
            let mut b = null_mut();
            let r = call!(s.0, 40, fn(u32, *mut P) -> Hr, 0, &mut b);
            let b = got(r, b, "中身")?.ask(&DXBUF, "GPU の中身")?;
            let mut t = null_mut();
            let r = call!(b.0, 3, fn(*const Guid, *mut P) -> Hr, &TEX2D, &mut t);
            let t = got(r, t, "GPU の中身")?;
            let mut k = 0u32;
            call!(b.0, 4, fn(*mut u32) -> Hr, &mut k);
            if self.turn.is_none() {
                self.turn = Some(self.turner()?)
            }
            let (g, u) = (&self.g, self.turn.as_mut().unwrap());
            let i = match u.seen.iter().position(|x| x.0 == t.0 && x.1 == k) {
                Some(i) => i,
                None => {
                    let d = [0u32, 1, 0, k];
                    let mut v = null_mut();
                    let r = call!(
                        g.vd.0,
                        8,
                        fn(P, P, *const u32, *mut P) -> Hr,
                        t.0,
                        u.en.0,
                        d.as_ptr(),
                        &mut v
                    );
                    let v = got(r, v, "変換の入口")?;
                    u.seen.push((t.0, k, t, v));
                    u.seen.len() - 1
                }
            };
            let st = St {
                on: 1,
                out: 0,
                idx: 0,
                past: 0,
                fut: 0,
                a: null_mut(),
                v: u.seen[i].3 .0,
                b: null_mut(),
                c: null_mut(),
                d: null_mut(),
                e: null_mut(),
            };
            ck(
                call!(
                    g.vc.0,
                    53,
                    fn(P, P, u32, u32, *const St) -> Hr,
                    u.vp.0,
                    u.view.0,
                    0,
                    1,
                    &st
                ),
                "変換する",
            )?;
            call!(g.ctx.0, 47, fn(P, P) -> (), u.read.0, u.tex.0);
            let mut m = Map {
                p: null(),
                row: 0,
                dep: 0,
            };
            ck(
                call!(
                    g.ctx.0,
                    14,
                    fn(P, u32, u32, u32, *mut Map) -> Hr,
                    u.read.0,
                    0,
                    1,
                    0,
                    &mut m
                ),
                "読み出し",
            )?;
            f(m.p, m.row as usize);
            call!(g.ctx.0, 15, fn(P, u32) -> (), u.read.0, 0);
            Ok(true)
        }
    }
    unsafe fn turner(&self) -> R<Turn> {
        let (a, w, h) = self.area()?;
        let (g, (ow, oh)) = (&self.g, self.out);
        let d = Cd {
            ff: 0,
            ir: [60, 1],
            iw: w,
            ih: h,
            or: [60, 1],
            ow: ow as u32,
            oh: oh as u32,
            us: 1,
        };
        let mut p = null_mut();
        let r = call!(g.vd.0, 10, fn(*const Cd, *mut P) -> Hr, &d, &mut p);
        let en = got(r, p, "変換の一覧")?;
        let mut p = null_mut();
        let r = call!(g.vd.0, 4, fn(P, u32, *mut P) -> Hr, en.0, 0, &mut p);
        let vp = got(r, p, "変換")?;
        let (i, o) = (20u32, 0u32);
        call!(g.vc.0, 28, fn(P, u32, *const u32) -> (), vp.0, 0, &i);
        call!(g.vc.0, 15, fn(P, *const u32) -> (), vp.0, &o);
        call!(g.vc.0, 27, fn(P, u32, u32) -> (), vp.0, 0, 0);
        call!(g.vc.0, 37, fn(P, u32, i32) -> (), vp.0, 0, 0);
        call!(
            g.vc.0,
            30,
            fn(P, u32, i32, *const Rect) -> (),
            vp.0,
            0,
            1,
            &a
        );
        let tex = g.canvas(ow, oh)?;
        let d = [1u32, 0, 0, 0];
        let mut v = null_mut();
        let r = call!(
            g.vd.0,
            9,
            fn(P, P, *const u32, *mut P) -> Hr,
            tex.0,
            en.0,
            d.as_ptr(),
            &mut v
        );
        let view = got(r, v, "変換の出口")?;
        Ok(Turn {
            en,
            vp,
            view,
            tex,
            read: g.tex(ow, oh, 87, 3, 0, 0x20000)?,
            seen: vec![],
        })
    }
}
