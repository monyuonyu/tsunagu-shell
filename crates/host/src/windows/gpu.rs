//! Windows: 画面の取り込み（DXGI）と、動画の圧縮の回路（Media Foundation の H.265・H.264）。絵は GPU の中だけで動かし、できた物だけを受け取る
//! 使えない機械・使えない場面では Err を返す。呼ぶ側は GDI と JPEG に戻る。何番目の関数かは tools/com/vt.c で出した
use crate::late::*;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
pub type P = *mut c_void;
pub type Hr = i32;
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct Guid(u32, u16, u16, [u8; 8]);
pub const fn g(a: u32, b: u16, c: u16, d: u64) -> Guid {
    Guid(a, b, c, d.to_be_bytes())
}
pub const TEX2D: Guid = g(0x6f15aaf2, 0xd208, 0x4e89, 0x9ab4489535d34f9c);
const VDEV: Guid = g(0x10ec4d5b, 0x975a, 0x4689, 0xb9e4d0aac30fe333);
const VCTX: Guid = g(0x61f21c45, 0x3c0e, 0x4a74, 0x9cea67100d9ad5e4);
const MULTI: Guid = g(0x9b7e4e00, 0x342c, 0x4106, 0xa19f4f2704f689f0);
const DXDEV: Guid = g(0x54ec77fa, 0x1377, 0x44e6, 0x8c3288fd5f44c84c);
const FAC: Guid = g(0x770aae78, 0xf26f, 0x4dba, 0xa829253c83d1b387);
const OUT1: Guid = g(0x00cddea8, 0x939b, 0x4b83, 0xa340a685226666cc);
pub const MFT: Guid = g(0xbf94c121, 0x5b05, 0x4e6f, 0x8000ba598961414d);
const EVGEN: Guid = g(0x2cd0bd52, 0xbcd5, 0x4b89, 0xb62ceadc0c031e7d);
const CODEC: Guid = g(0x901db4c7, 0x31ce, 0x41a2, 0x85dc8fa0bf41b8da);
const CAT: Guid = g(0xf79eac7d, 0xe545, 0x4387, 0xbdeed647d7bde42a);
pub const VIDEO: Guid = g(0x73646976, 0, 0x10, 0x800000aa00389b71);
pub const NV12: Guid = g(0x3231564e, 0, 0x10, 0x800000aa00389b71);
pub const H264: Guid = g(0x34363248, 0, 0x10, 0x800000aa00389b71);
pub const HEVC: Guid = g(0x43564548, 0, 0x10, 0x800000aa00389b71);
pub const MAJOR: Guid = g(0x48eba18e, 0xf8c9, 0x4687, 0xbf110a74c9f96a8f);
pub const SUB: Guid = g(0xf7e34c9a, 0x42e8, 0x4714, 0xb74bcb29d72c35e5);
const BITRATE: Guid = g(0x20332624, 0xfb0d, 0x4d9e, 0xbd0dcbf6786c102e);
pub const SIZE: Guid = g(0x1652c33d, 0xd6b2, 0x4012, 0xb83472030849a37d);
pub const RATE: Guid = g(0xc459a2e8, 0x3d2c, 0x4e44, 0xb132fee5156c7bb0);
pub const LACE: Guid = g(0xe2724bb8, 0xe676, 0x4806, 0xb4b2a8d6efb44ccd);
const ASPECT: Guid = g(0xc6376a1e, 0x8d0a, 0x4027, 0xbe456d9a0ad39bb6);
const PROFILE: Guid = g(0xad76a80b, 0x2d5c, 0x4e0b, 0xb37564e520137036);
const RANGE: Guid = g(0xc21b8ee5, 0xb956, 0x4071, 0x8daf325edf5cab11);
const MATRIX: Guid = g(0x3e23d450, 0x2c75, 0x4d25, 0xa00eb91670d12327);
const UNLOCK: Guid = g(0xe5666d6b, 0x3422, 0x4eb6, 0xa421da7db1f8e207);
pub const LOWLAT: Guid = g(0x9c27891a, 0xed7a, 0x40e1, 0x88e8b22727a024ee);
const CLEAN: Guid = g(0x9cdf01d8, 0xa0f0, 0x43ba, 0xb077eaa06cbd728a);
const C_MODE: Guid = g(0x1c0608e9, 0x370c, 0x4710, 0x8a58cb6181c42423);
const C_RATE: Guid = g(0xf7222374, 0x2144, 0x4815, 0xb550a37f8e12ee52);
const C_BUF: Guid = g(0x0db96574, 0xb6a4, 0x4c8b, 0x81063773de0310cd);
const C_GOP: Guid = g(0x95f31b26, 0x95a4, 0x41aa, 0x9303246a7fc6eef1);
const C_KEY: Guid = g(0x398c1b98, 0x8353, 0x475a, 0x9ef28f265d260345);
const C_B: Guid = g(0x8d390aac, 0xdc5c, 0x4200, 0xb57f814d04babab2);
const C_FAST: Guid = g(0x98332df8, 0x03cd, 0x476b, 0x89fa3f9e442dec9f);
macro_rules! call { ($o:expr, $n:expr, fn($($t:ty),*) -> $r:ty $(, $a:expr)*) => {{ let o: P = $o; let f: unsafe extern "system" fn(P $(, $t)*) -> $r = std::mem::transmute(*(*o.cast::<*const *const c_void>()).add($n)); f(o $(, $a)*) }}; }
#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(p: P, f: u32) -> Hr;
    fn CoTaskMemFree(p: P);
}
/// COM の物 1 つ。捨てると手放す
pub struct C(pub P);
unsafe impl Send for C {}
impl Drop for C {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { call!(self.0, 2, fn() -> u32) };
        }
    }
}
pub type R<T> = Result<T, String>;
pub fn ck(h: Hr, w: &str) -> R<()> {
    if h < 0 {
        Err(format!("{w} {h:08x}"))
    } else {
        Ok(())
    }
}
pub fn got(h: Hr, p: P, w: &str) -> R<C> {
    let c = C(p);
    ck(h, w)?;
    if p.is_null() {
        return Err(format!("{w} 空"));
    }
    Ok(c)
}
impl C {
    pub fn ask(&self, i: &Guid, w: &str) -> R<C> {
        let mut p = null_mut();
        let h = unsafe { call!(self.0, 0, fn(*const Guid, *mut P) -> Hr, i, &mut p) };
        got(h, p, w)
    }
    pub unsafe fn u32(&self, k: &Guid, v: u32) -> Hr {
        call!(self.0, 21, fn(*const Guid, u32) -> Hr, k, v)
    }
    pub unsafe fn u64(&self, k: &Guid, a: u32, b: u32) -> Hr {
        call!(
            self.0,
            22,
            fn(*const Guid, u64) -> Hr,
            k,
            (a as u64) << 32 | b as u64
        )
    }
    pub unsafe fn id(&self, k: &Guid, v: &Guid) -> Hr {
        call!(self.0, 24, fn(*const Guid, *const Guid) -> Hr, k, v)
    }
}
#[repr(C)]
struct Td {
    w: u32,
    h: u32,
    mips: u32,
    n: u32,
    fmt: u32,
    sc: u32,
    sq: u32,
    usage: u32,
    bind: u32,
    cpu: u32,
    misc: u32,
}
#[repr(C)]
#[derive(Default)]
struct Info {
    last: i64,
    mouse: i64,
    count: u32,
    merged: i32,
    guard: i32,
    pos: [i32; 3],
    meta: u32,
    shape: u32,
}
#[repr(C)]
#[derive(Default)]
struct Dd {
    w: u32,
    h: u32,
    rate: [u32; 2],
    fmt: u32,
    sl: u32,
    sc: u32,
    rot: u32,
    sys: i32,
}
#[repr(C)]
pub struct Map {
    pub p: *const u8,
    pub row: u32,
    pub dep: u32,
}
#[repr(C)]
pub struct Cd {
    pub ff: u32,
    pub ir: [u32; 2],
    pub iw: u32,
    pub ih: u32,
    pub or: [u32; 2],
    pub ow: u32,
    pub oh: u32,
    pub us: u32,
}
#[repr(C)]
pub struct St {
    pub on: i32,
    pub out: u32,
    pub idx: u32,
    pub past: u32,
    pub fut: u32,
    pub a: P,
    pub v: P,
    pub b: P,
    pub c: P,
    pub d: P,
    pub e: P,
}
#[repr(C)]
struct Var {
    t: u16,
    r: [u16; 3],
    v: u64,
    w: u64,
}
#[repr(C)]
pub struct Ob {
    pub id: u32,
    pub s: P,
    pub st: u32,
    pub ev: P,
}
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

/// 糸をまたいで使えるのは、作るときに「糸の守り」（SetMultithreadProtected）を入れているため
pub struct Gpu {
    pub dev: C,
    pub ctx: C,
    pub vd: C,
    pub vc: C,
}
unsafe impl Sync for Gpu {}
/// 板（GPU）につながった画面のうち、左上が at の物
unsafe fn out_at(a: &C, at: (i32, i32)) -> R<C> {
    let mut n = 0;
    loop {
        let mut o = null_mut();
        let h = call!(a.0, 7, fn(u32, *mut P) -> Hr, n, &mut o);
        let o = got(h, o, "この GPU には、その画面がつながっていない")?;
        let mut d = [0u32; 24];
        if call!(o.0, 7, fn(*mut u32) -> Hr, d.as_mut_ptr()) >= 0
            && (d[16] as i32, d[17] as i32) == at
            && d[20] != 0
        {
            return Ok(o);
        }
        n += 1
    }
}
/// その画面をつないでいる GPU。GPU が 2 つあるパソコンでは、既定の物とは限らない（違う GPU では、画面の写しを取れない）
unsafe fn board(at: (i32, i32)) -> Option<C> {
    let mut f = null_mut();
    let h = CreateDXGIFactory1(&FAC, &mut f);
    let f = got(h, f, "").ok()?;
    for n in 0..16 {
        let mut a = null_mut();
        let h = call!(f.0, 12, fn(u32, *mut P) -> Hr, n, &mut a);
        let a = got(h, a, "").ok()?;
        if out_at(&a, at).is_ok() {
            return Some(a);
        }
    }
    None
}
/// 装置そのものが失われた（作り直すしかない）か
pub fn lost(e: &str) -> bool {
    e.ends_with("887a0005") || e.ends_with("887a0007")
}
impl Gpu {
    /// 動画の変換ができるか
    pub fn turns(&self) -> R<()> {
        if self.vd.0.is_null() {
            Err("この GPU には、動画の変換がありません".into())
        } else {
            Ok(())
        }
    }
    pub fn new(at: (i32, i32)) -> R<Gpu> {
        unsafe {
            CoInitializeEx(null_mut(), 0);
            let (mut d, mut c) = (null_mut(), null_mut());
            let lv = [0xb100u32, 0xb000];
            let a = board(at);
            let mut h = -1;
            for fl in [0x820u32, 0x20] {
                if let Some(a) = &a {
                    if h < 0 {
                        (d, c) = (null_mut(), null_mut());
                        h = D3D11CreateDevice(
                            a.0,
                            0,
                            null_mut(),
                            fl,
                            lv.as_ptr(),
                            2,
                            7,
                            &mut d,
                            null_mut(),
                            &mut c,
                        )
                    }
                }
                if h < 0 {
                    (d, c) = (null_mut(), null_mut());
                    h = D3D11CreateDevice(
                        null_mut(),
                        1,
                        null_mut(),
                        fl,
                        lv.as_ptr(),
                        2,
                        7,
                        &mut d,
                        null_mut(),
                        &mut c,
                    )
                }
            } /* 0x800（動画も扱う）を断る GPU なら、無しで */
            let ctx = C(c);
            let dev = got(h, d, "D3D11")?;
            let m = dev.ask(&MULTI, "糸")?;
            call!(m.0, 5, fn(i32) -> i32, 1);
            let (vd, vc) = match (dev.ask(&VDEV, "絵の変換"), ctx.ask(&VCTX, "絵の変換")) {
                (Ok(d), Ok(c)) => (d, c),
                _ => (C(null_mut()), C(null_mut())),
            }; /* 動画の変換が無い GPU（仮想の機械など）でも、画面の写しは取れる */
            Ok(Gpu { dev, ctx, vd, vc })
        }
    }
    pub fn tex(&self, w: usize, h: usize, fmt: u32, usage: u32, bind: u32, cpu: u32) -> R<C> {
        let d = Td {
            w: w as u32,
            h: h as u32,
            mips: 1,
            n: 1,
            fmt,
            sc: 1,
            sq: 0,
            usage,
            bind,
            cpu,
            misc: 0,
        };
        let mut t = null_mut();
        let h = unsafe {
            call!(
                self.dev.0,
                5,
                fn(*const Td, P, *mut P) -> Hr,
                &d,
                null_mut(),
                &mut t
            )
        };
        got(h, t, "絵の置き場")
    }
    /// GPU の中に置く絵（BGRX）
    pub fn canvas(&self, w: usize, h: usize) -> R<C> {
        self.tex(w, h, 87, 0, 0x28, 0)
    }
    /// CPU の絵を、GPU の絵へ写す
    pub fn fill(&self, t: &C, px: &[u8], w: usize) {
        unsafe {
            call!(
                self.ctx.0,
                48,
                fn(P, u32, P, *const u8, u32, u32) -> (),
                t.0,
                0,
                null_mut(),
                px.as_ptr(),
                w as u32 * 4,
                0
            )
        }
    }
}
/// 画面の写し。変わったときだけ起きる
pub struct Dup {
    d: C,
    pub w: usize,
    pub h: usize,
    pub tex: C,
    read: C,
    held: bool,
    first: bool,
}
impl Dup {
    pub fn new(g: &Gpu, at: (i32, i32)) -> R<Dup> {
        unsafe {
            let x = g.dev.ask(&DXDEV, "DXGI")?;
            let mut a = null_mut();
            let h = call!(x.0, 7, fn(*mut P) -> Hr, &mut a);
            let a = got(h, a, "板")?;
            let o = out_at(&a, at)?.ask(&OUT1, "画面 1")?;
            let mut d = null_mut();
            let h = call!(o.0, 22, fn(P, *mut P) -> Hr, g.dev.0, &mut d);
            let d = got(h, d, "写し")?;
            let mut i = Dd::default();
            call!(d.0, 7, fn(*mut Dd) -> (), &mut i);
            if i.rot > 1 {
                return Err("回した画面".into());
            }
            let (w, h) = (i.w as usize, i.h as usize);
            Ok(Dup {
                d,
                w,
                h,
                tex: g.canvas(w, h)?,
                read: g.tex(w, h, 87, 3, 0, 0x20000)?,
                held: false,
                first: true,
            })
        }
    }
    /// 次の変化を待つ。None なら時間切れ。返すのは変わった四角（中身が動いただけの所も含む）
    pub fn wait(&mut self, g: &Gpu, ms: u32) -> R<Option<Vec<Rect>>> {
        unsafe {
            self.free();
            let mut i = Info::default();
            let mut r = null_mut();
            let h = call!(
                self.d.0,
                8,
                fn(u32, *mut Info, *mut P) -> Hr,
                ms,
                &mut i,
                &mut r
            );
            if h as u32 == 0x887a0027 {
                return Ok(None);
            }
            let r = got(h, r, "取り込み")?;
            self.held = true;
            if i.last == 0 && !self.first {
                return Ok(None);
            } // 矢印だけが動いた（作った直後の 1 枚は、時刻が 0 でも今の画面）
            let t = r.ask(&TEX2D, "絵")?;
            call!(g.ctx.0, 47, fn(P, P) -> (), self.tex.0, t.0);
            let mut v = Vec::new();
            if !std::mem::take(&mut self.first) && i.meta > 0 {
                let mut b = vec![[0i32; 6]; i.meta as usize / 24 + 1];
                let mut n = 0;
                let sz = b.len() as u32 * 24;
                if call!(
                    self.d.0,
                    10,
                    fn(u32, *mut [i32; 6], *mut u32) -> Hr,
                    sz,
                    b.as_mut_ptr(),
                    &mut n
                ) >= 0
                {
                    for m in &b[..n as usize / 24] {
                        v.push(Rect {
                            l: m[2],
                            t: m[3],
                            r: m[4],
                            b: m[5],
                        })
                    }
                }
                let mut b = vec![Rect::default(); i.meta as usize / 16 + 1];
                let sz = b.len() as u32 * 16;
                if call!(
                    self.d.0,
                    9,
                    fn(u32, *mut Rect, *mut u32) -> Hr,
                    sz,
                    b.as_mut_ptr(),
                    &mut n
                ) >= 0
                {
                    v.extend_from_slice(&b[..n as usize / 16])
                }
            }
            if v.is_empty() {
                v.push(Rect {
                    l: 0,
                    t: 0,
                    r: self.w as i32,
                    b: self.h as i32,
                })
            }
            self.free();
            Ok(Some(v))
        }
    }
    fn free(&mut self) {
        if self.held {
            unsafe { call!(self.d.0, 14, fn() -> Hr) };
            self.held = false
        }
    }
    /// いまの絵を、CPU が読める所へ
    pub fn pixels(&self, g: &Gpu, out: &mut Vec<u8>) -> R<()> {
        unsafe {
            call!(g.ctx.0, 47, fn(P, P) -> (), self.read.0, self.tex.0);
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
                    self.read.0,
                    0,
                    1,
                    0,
                    &mut m
                ),
                "読み出し",
            )?;
            let n = self.w * 4;
            out.resize(n * self.h, 0);
            for y in 0..self.h {
                std::ptr::copy_nonoverlapping(
                    m.p.add(y * m.row as usize),
                    out.as_mut_ptr().add(y * n),
                    n,
                )
            }
            call!(g.ctx.0, 15, fn(P, u32) -> (), self.read.0, 0);
            Ok(())
        }
    }
}
impl Drop for Dup {
    fn drop(&mut self) {
        self.free()
    }
}

/// この機械にある圧縮の回路（CAN_H264・CAN_HEVC）
pub fn kinds() -> u8 {
    unsafe {
        CoInitializeEx(null_mut(), 0);
        if MFStartup(0x20070, 1) < 0 {
            return 0;
        }
        [(H264, 8), (HEVC, 16)]
            .iter()
            .map(|(k, b)| {
                let (i, o) = ([VIDEO, NV12], [VIDEO, *k]);
                let (mut a, mut n) = (null_mut(), 0);
                if MFTEnumEx(CAT, 0x44, &i, &o, &mut a, &mut n) < 0 {
                    return 0;
                }
                let some = n > 0;
                for k in 0..n as usize {
                    drop(C(*a.add(k)))
                }
                CoTaskMemFree(a.cast());
                if some {
                    *b
                } else {
                    0
                }
            })
            .sum()
    }
}
/// 起こした部品（圧縮・開く回路）。使い終わりや、用意の途中でだめだったときに、必ず閉じる
pub struct Live(pub C);
impl Drop for Live {
    fn drop(&mut self) {
        unsafe { call!(self.0 .0, 34, fn() -> Hr) };
    }
}
/// 圧縮の回路。1 枚入れると 1 枚出る（溜めない）
pub struct Enc {
    _act: Live,
    mft: C,
    ev: C,
    api: Option<C>,
    vp: C,
    en: C,
    nv: Vec<(C, C)>,
    _man: C,
    w: usize,
    h: usize,
    fps: u32,
    n: u64,
    need: u32,
    pub hevc: bool,
    rate: u32,
    own: bool,
    src: (P, Option<C>),
}
unsafe impl Send for Enc {}
impl Enc {
    /// (w, h) の絵を (ow, oh) に縮めて圧縮する。大きさは偶数
    pub fn new(
        g: &Gpu,
        hevc: bool,
        (w, h): (usize, usize),
        (ow, oh): (usize, usize),
        fps: u32,
        rate: u32,
    ) -> R<Enc> {
        g.turns()?;
        unsafe {
            CoInitializeEx(null_mut(), 0);
            ck(MFStartup(0x20070, 1), "MF")?;
            let kind = if hevc { &HEVC } else { &H264 };
            let (i, o) = ([VIDEO, NV12], [VIDEO, *kind]);
            let (mut a, mut n) = (null_mut(), 0);
            ck(MFTEnumEx(CAT, 0x44, &i, &o, &mut a, &mut n), "圧縮の一覧")?;
            let l: Vec<C> = (0..n as usize).map(|k| C(*a.add(k))).collect();
            CoTaskMemFree(a.cast());
            let mut why = "圧縮の回路がありません".to_string();
            for act in l {
                match Enc::with(Live(act), g, hevc, (w, h), (ow, oh), fps, rate) {
                    Ok(e) => return Ok(e),
                    Err(e) => why = e,
                }
            }
            Err(why)
        }
    } // GPU が 2 つあると、別の GPU の回路が先に並ぶことがある
    unsafe fn with(
        act: Live,
        g: &Gpu,
        hevc: bool,
        (w, h): (usize, usize),
        (ow, oh): (usize, usize),
        fps: u32,
        rate: u32,
    ) -> R<Enc> {
        let kind = if hevc { &HEVC } else { &H264 };
        let mut m = null_mut();
        let r = call!(act.0 .0, 33, fn(*const Guid, *mut P) -> Hr, &MFT, &mut m);
        let mft = got(r, m, "圧縮")?;
        let mut at = null_mut();
        let r = call!(mft.0, 8, fn(*mut P) -> Hr, &mut at);
        let at = got(r, at, "性質")?;
        ck(at.u32(&UNLOCK, 1), "鍵")?;
        at.u32(&LOWLAT, 1);
        let (mut t, mut m) = (0, null_mut());
        let r = MFCreateDXGIDeviceManager(&mut t, &mut m);
        let man = got(r, m, "GPU の係")?;
        ck(call!(man.0, 7, fn(P, u32) -> Hr, g.dev.0, t), "GPU の係")?;
        ck(
            call!(mft.0, 23, fn(u32, usize) -> Hr, 2, man.0 as usize),
            "GPU を渡す",
        )?;
        let api = mft.ask(&CODEC, "細かい設定").ok();
        let mut e = Enc {
            _act: act,
            ev: mft.ask(&EVGEN, "合図")?,
            mft,
            api,
            vp: C(null_mut()),
            en: C(null_mut()),
            nv: vec![],
            _man: man,
            w: ow,
            h: oh,
            fps,
            n: 0,
            need: 0,
            hevc,
            rate,
            own: true,
            src: (null_mut(), None),
        };
        e.set(&C_MODE, 0);
        e.set(&C_RATE, rate);
        e.set(&C_BUF, rate / fps * 2);
        e.set(&C_GOP, 0x7fff_ffff);
        e.set(&C_B, 0);
        e.set(&C_FAST, 30);
        if let Some(a) = &e.api {
            let v = Var {
                t: 11,
                r: [0; 3],
                v: 0xffff,
                w: 0,
            };
            call!(a.0, 9, fn(*const Guid, *const Var) -> Hr, &LOWLAT, &v);
        }
        let ty = |s: &Guid| -> R<C> {
            let mut t = null_mut();
            let r = MFCreateMediaType(&mut t);
            let t = got(r, t, "形")?;
            t.id(&MAJOR, &VIDEO);
            t.id(&SUB, s);
            t.u64(&SIZE, ow as u32, oh as u32);
            t.u64(&RATE, fps, 1);
            t.u64(&ASPECT, 1, 1);
            t.u32(&LACE, 2);
            t.u32(&RANGE, 2);
            t.u32(&MATRIX, 1);
            Ok(t)
        };
        let t = ty(kind)?;
        t.u32(&BITRATE, rate);
        t.u32(&PROFILE, if hevc { 1 } else { 100 });
        ck(
            call!(e.mft.0, 16, fn(u32, P, u32) -> Hr, 0, t.0, 0),
            "出す形",
        )?;
        let t = ty(&NV12)?;
        ck(
            call!(e.mft.0, 15, fn(u32, P, u32) -> Hr, 0, t.0, 0),
            "入れる形",
        )?;
        let mut si = [0u32; 3];
        if call!(e.mft.0, 7, fn(u32, *mut u32) -> Hr, 0, si.as_mut_ptr()) >= 0 {
            e.own = si[0] & 0x300 != 0
        }
        if !e.own {
            return Err("出口を自分で用意する回路には対応していません".into());
        }
        let d = Cd {
            ff: 0,
            ir: [fps, 1],
            iw: w as u32,
            ih: h as u32,
            or: [fps, 1],
            ow: ow as u32,
            oh: oh as u32,
            us: 1,
        };
        let mut p = null_mut();
        let r = call!(g.vd.0, 10, fn(*const Cd, *mut P) -> Hr, &d, &mut p);
        e.en = got(r, p, "変換の一覧")?;
        let mut p = null_mut();
        let r = call!(g.vd.0, 4, fn(P, u32, *mut P) -> Hr, e.en.0, 0, &mut p);
        e.vp = got(r, p, "変換")?;
        let (a, b) = (0u32, 20u32);
        call!(g.vc.0, 28, fn(P, u32, *const u32) -> (), e.vp.0, 0, &a);
        call!(g.vc.0, 15, fn(P, *const u32) -> (), e.vp.0, &b);
        call!(g.vc.0, 27, fn(P, u32, u32) -> (), e.vp.0, 0, 0);
        call!(g.vc.0, 37, fn(P, u32, i32) -> (), e.vp.0, 0, 0);
        for _ in 0..4 {
            let t = g.tex(ow, oh, 103, 0, 0x20, 0)?;
            let d = [1u32, 0, 0, 0];
            let mut v = null_mut();
            let r = call!(
                g.vd.0,
                9,
                fn(P, P, *const u32, *mut P) -> Hr,
                t.0,
                e.en.0,
                d.as_ptr(),
                &mut v
            );
            let v = got(r, v, "変換の出口")?;
            e.nv.push((t, v))
        }
        ck(
            call!(e.mft.0, 23, fn(u32, usize) -> Hr, 0x1000_0000, 0),
            "始め",
        )?;
        ck(
            call!(e.mft.0, 23, fn(u32, usize) -> Hr, 0x1000_0003, 0),
            "始め",
        )?;
        Ok(e)
    }
    fn set(&self, k: &Guid, v: u32) -> bool {
        self.api.as_ref().is_some_and(|a| {
            let v = Var {
                t: 19,
                r: [0; 3],
                v: v as u64,
                w: 0,
            };
            unsafe { call!(a.0, 9, fn(*const Guid, *const Var) -> Hr, k, &v) >= 0 }
        })
    }
    /// 1 秒あたりのビット数を、動いたまま変える
    pub fn pace(&mut self, rate: u32) -> bool {
        if rate.abs_diff(self.rate) * 10 < self.rate {
            return true;
        }
        let y = self.set(&C_RATE, rate);
        self.set(&C_BUF, rate / self.fps * 2);
        if y {
            self.rate = rate
        }
        y
    }
    fn event(&mut self, until: Instant) -> R<u32> {
        loop {
            unsafe {
                let mut e = null_mut();
                let r = call!(self.ev.0, 3, fn(u32, *mut P) -> Hr, 1, &mut e);
                if r >= 0 && !e.is_null() {
                    let e = C(e);
                    let mut k = 0;
                    call!(e.0, 33, fn(*mut u32) -> Hr, &mut k);
                    return Ok(k);
                }
            }
            if Instant::now() > until {
                return Err("圧縮の回路が答えません".into());
            }
            std::thread::sleep(Duration::from_micros(200))
        }
    }
    /// 1 枚。key なら、前の絵に頼らない絵にする。返す 2 つ目は、頼らない絵だったか
    pub fn one(&mut self, g: &Gpu, t: &C, key: bool) -> R<(Vec<u8>, bool)> {
        unsafe {
            let until = Instant::now() + Duration::from_millis(500);
            if self.src.0 != t.0 {
                let d = [0u32, 1, 0, 0];
                let mut v = null_mut();
                let r = call!(
                    g.vd.0,
                    8,
                    fn(P, P, *const u32, *mut P) -> Hr,
                    t.0,
                    self.en.0,
                    d.as_ptr(),
                    &mut v
                );
                self.src = (t.0, Some(got(r, v, "変換の入口")?))
            }
            let (nv, view) = &self.nv[self.n as usize % 4];
            let (nv, view) = (nv.0, view.0);
            let s = St {
                on: 1,
                out: 0,
                idx: 0,
                past: 0,
                fut: 0,
                a: null_mut(),
                v: self.src.1.as_ref().unwrap().0,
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
                    self.vp.0,
                    view,
                    0,
                    1,
                    &s
                ),
                "変換する",
            )?;
            if key {
                self.set(&C_KEY, 1);
            }
            while self.need == 0 {
                if self.event(until)? == 0x259 {
                    self.need += 1
                }
            }
            self.need -= 1;
            let mut b = null_mut();
            let r = MFCreateDXGISurfaceBuffer(&TEX2D, nv, 0, 0, &mut b);
            let b = got(r, b, "包み")?;
            call!(b.0, 6, fn(u32) -> Hr, (self.w * self.h * 3 / 2) as u32);
            let mut s = null_mut();
            let r = MFCreateSample(&mut s);
            let s = got(r, s, "包み")?;
            call!(s.0, 42, fn(P) -> Hr, b.0);
            let d = 10_000_000 / self.fps as i64;
            call!(s.0, 36, fn(i64) -> Hr, self.n as i64 * d);
            call!(s.0, 38, fn(i64) -> Hr, d);
            self.n += 1;
            ck(
                call!(self.mft.0, 24, fn(u32, P, u32) -> Hr, 0, s.0, 0),
                "入れる",
            )?;
            let mut again = 0;
            let s = loop {
                loop {
                    match self.event(until)? {
                        0x259 => self.need += 1,
                        0x25a => break,
                        _ => (),
                    }
                }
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
                let _e = C(o.ev);
                if r as u32 == 0xc00d6d61 && again < 2 {
                    drop(C(o.s));
                    again += 1;
                    let mut t = null_mut();
                    let r = call!(self.mft.0, 14, fn(u32, u32, *mut P) -> Hr, 0, 0, &mut t);
                    let t = got(r, t, "出す形")?;
                    ck(
                        call!(self.mft.0, 16, fn(u32, P, u32) -> Hr, 0, t.0, 0),
                        "出す形",
                    )?;
                    continue;
                }
                break got(r, o.s, "出す")?;
            }; // 出す形を決め直してほしい、と言ってくる回路がある
            let mut k = 0;
            call!(s.0, 7, fn(*const Guid, *mut u32) -> Hr, &CLEAN, &mut k);
            let mut b = null_mut();
            let r = call!(s.0, 41, fn(*mut P) -> Hr, &mut b);
            let b = got(r, b, "中身")?;
            let (mut p, mut n) = (null::<u8>(), 0u32);
            ck(
                call!(
                    b.0,
                    3,
                    fn(*mut *const u8, *mut u32, *mut u32) -> Hr,
                    &mut p,
                    null_mut(),
                    &mut n
                ),
                "中身",
            )?;
            let v = std::slice::from_raw_parts(p, n as usize).to_vec();
            call!(b.0, 4, fn() -> Hr);
            Ok((v, k != 0))
        }
    }
}
