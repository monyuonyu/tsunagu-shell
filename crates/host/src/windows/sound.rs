//! Windows: いま鳴っている音（既定の出口）を取り出し、AAC にして渡す。鳴っていない間は何も送らない
use crate::{
    gpu::{ck, g, got, Guid, Hr, C, P, R},
    late::*,
};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::{Duration, Instant},
};
const ENUM: Guid = g(0xbcde0395, 0xe52f, 0x467c, 0x8e3dc4579291692e);
const IENUM: Guid = g(0xa95664d2, 0x9614, 0x4f35, 0xa746de8db63617e6);
const CLIENT: Guid = g(0x1cb9ad4c, 0xdbfa, 0x4c32, 0xb178c2f568a703b2);
const CAP: Guid = g(0xc8adbd64, 0xe71e, 0x48a0, 0xa4de185c395cd317);
const AUDIO: Guid = g(0x73647561, 0, 0x10, 0x800000aa00389b71);
const PCM: Guid = g(1, 0, 0x10, 0x800000aa00389b71);
const AAC: Guid = g(0x1610, 0, 0x10, 0x800000aa00389b71);
const CAT: Guid = g(0x91c64bd0, 0xf91e, 0x4d8c, 0x9276db248279d975);
const MFT: Guid = g(0xbf94c121, 0x5b05, 0x4e6f, 0x8000ba598961414d);
const MAJOR: Guid = g(0x48eba18e, 0xf8c9, 0x4687, 0xbf110a74c9f96a8f);
const SUB: Guid = g(0xf7e34c9a, 0x42e8, 0x4714, 0xb74bcb29d72c35e5);
const CH: Guid = g(0x37e48bf5, 0x645e, 0x4c5b, 0x89deada9e29b696a);
const HZ: Guid = g(0x5faeeae7, 0x0290, 0x4c31, 0x9e8ac534f68d9dba);
const BITS: Guid = g(0xf2deb57f, 0x40fa, 0x4764, 0xaa33ed4f2d1ff669);
const AVG: Guid = g(0x1aab75c8, 0xcfef, 0x451c, 0xab95ac034b8e1731);
const ALIGN: Guid = g(0x322de230, 0x9eeb, 0x43bd, 0xab7aff412251541d);
const PAY: Guid = g(0xbfbabe79, 0x7434, 0x4d1c, 0x94f072a3b9e17188);
#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(p: P, f: u32) -> Hr;
    fn CoCreateInstance(c: *const Guid, o: P, x: u32, i: *const Guid, p: *mut P) -> Hr;
    fn CoTaskMemFree(p: P);
}
#[repr(C)]
struct Ob {
    id: u32,
    s: P,
    st: u32,
    ev: P,
}
/// 48000 回・左右 2 つの 16 ビットを、1024 組ずつ AAC に
struct Aac {
    m: C,
    n: i64,
    buf: Vec<i16>,
}
impl Aac {
    pub(crate) fn new() -> R<Aac> {
        unsafe {
            ck(MFStartup(0x20070, 1), "MF")?;
            let (i, o) = ([AUDIO, PCM], [AUDIO, AAC]);
            let (mut a, mut n) = (null_mut(), 0);
            ck(MFTEnumEx(CAT, 0x41, &i, &o, &mut a, &mut n), "音の一覧")?;
            let l: Vec<C> = (0..n as usize).map(|k| C(*a.add(k))).collect();
            CoTaskMemFree(a.cast());
            let act = l.first().ok_or("音を縮める部品がありません")?;
            let mut m = null_mut();
            let r = call!(act.0, 33, fn(*const Guid, *mut P) -> Hr, &MFT, &mut m);
            let m = got(r, m, "音")?;
            let ty = |s: &Guid, avg: u32| -> R<C> {
                let mut t = null_mut();
                let r = MFCreateMediaType(&mut t);
                let t = got(r, t, "音の形")?;
                t.id(&MAJOR, &AUDIO);
                t.id(&SUB, s);
                t.u32(&CH, 2);
                t.u32(&HZ, 48000);
                t.u32(&BITS, 16);
                t.u32(&AVG, avg);
                Ok(t)
            };
            let t = ty(&PCM, 192_000)?;
            t.u32(&ALIGN, 4);
            ck(call!(m.0, 15, fn(u32, P, u32) -> Hr, 0, t.0, 0), "音の入口")?;
            let t = ty(&AAC, 16_000)?;
            t.u32(&PAY, 0);
            ck(call!(m.0, 16, fn(u32, P, u32) -> Hr, 0, t.0, 0), "音の出口")?;
            ck(call!(m.0, 23, fn(u32, usize) -> Hr, 0x1000_0000, 0), "音")?;
            Ok(Aac {
                m,
                n: 0,
                buf: vec![],
            })
        }
    }
    fn put(&mut self, d: &[i16], out: &mut dyn FnMut(Vec<u8>) -> bool) -> R<bool> {
        self.buf.extend_from_slice(d);
        while self.buf.len() >= 2048 {
            unsafe {
                let mut b = null_mut();
                let r = MFCreateMemoryBuffer(4096, &mut b);
                let b = got(r, b, "音の箱")?;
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
                    "音の箱",
                )?;
                std::ptr::copy_nonoverlapping(self.buf.as_ptr().cast(), p, 4096);
                call!(b.0, 4, fn() -> Hr);
                call!(b.0, 6, fn(u32) -> Hr, 4096);
                self.buf.drain(..2048);
                let mut s = null_mut();
                let r = MFCreateSample(&mut s);
                let s = got(r, s, "音の箱")?;
                call!(s.0, 42, fn(P) -> Hr, b.0);
                call!(s.0, 36, fn(i64) -> Hr, self.n * 10_000_000 / 48000);
                call!(s.0, 38, fn(i64) -> Hr, 1024 * 10_000_000 / 48000);
                self.n += 1024;
                ck(
                    call!(self.m.0, 24, fn(u32, P, u32) -> Hr, 0, s.0, 0),
                    "音を入れる",
                )?;
                loop {
                    let mut b = null_mut();
                    let r = MFCreateMemoryBuffer(8192, &mut b);
                    let b = got(r, b, "音の箱")?;
                    let mut s = null_mut();
                    let r = MFCreateSample(&mut s);
                    let s = got(r, s, "音の箱")?;
                    call!(s.0, 42, fn(P) -> Hr, b.0);
                    let mut o = Ob {
                        id: 0,
                        s: s.0,
                        st: 0,
                        ev: null_mut(),
                    };
                    let mut st = 0;
                    let r = call!(
                        self.m.0,
                        25,
                        fn(u32, u32, *mut Ob, *mut u32) -> Hr,
                        0,
                        1,
                        &mut o,
                        &mut st
                    );
                    let _e = C(o.ev);
                    if r as u32 == 0xc00d6d72 {
                        break;
                    }
                    ck(r, "音を出す")?;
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
                        "音の箱",
                    )?;
                    let v = std::slice::from_raw_parts(p, n as usize).to_vec();
                    call!(b.0, 4, fn() -> Hr);
                    if !v.is_empty() && !out(v) {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }
}
fn device() -> R<(C, String)> {
    unsafe {
        let mut e = null_mut();
        let r = CoCreateInstance(&ENUM, null_mut(), 23, &IENUM, &mut e);
        let e = got(r, e, "音の装置")?;
        let mut d = null_mut();
        let r = call!(e.0, 4, fn(u32, u32, *mut P) -> Hr, 0, 0, &mut d);
        let d = got(r, d, "音の出口がありません")?;
        let mut s = null_mut::<u16>();
        call!(d.0, 5, fn(*mut *mut u16) -> Hr, &mut s);
        let mut v = vec![];
        if !s.is_null() {
            while *s.add(v.len()) != 0 {
                v.push(*s.add(v.len()))
            }
            CoTaskMemFree(s.cast())
        }
        Ok((d, String::from_utf16_lossy(&v)))
    }
}
/// end になるまで、鳴っている音を out に渡し続ける。出口（スピーカーやイヤホン）が変われば、そちらに付いていく
/// aac が偽なら、自作の縮め方（wave.rs）で渡す。AAC の部品が無い Windows でも、相手が自作の縮め方を分かれば（or）そちらで鳴らす
pub fn run(
    end: &AtomicBool,
    aac: bool,
    or: bool,
    mut out: impl FnMut(u8, Vec<u8>) -> bool,
    tell: impl Fn(&str),
) {
    unsafe {
        CoInitializeEx(null_mut(), 0);
    }
    let mut was = String::new();
    while !end.load(SeqCst) {
        match once(end, aac, or, &mut out) {
            Ok(true) => (),
            Ok(false) => return,
            Err(e) => {
                // 同じわけは 1 回だけ書く（音の出口が無い機械で、記録がこれだけで埋まらないように）
                if e != was {
                    tell(&e)
                }
                was = e;
                for _ in 0..20 {
                    if end.load(SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100))
                }
            }
        }
    }
}
fn once(
    end: &AtomicBool,
    aac: bool,
    or: bool,
    out: &mut dyn FnMut(u8, Vec<u8>) -> bool,
) -> R<bool> {
    unsafe {
        let mut aac = if aac {
            match Aac::new() {
                Ok(a) => Some(a),
                Err(_) if or => None,
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        let mut wave = tsunagu_net::wave::Wave::default();
        let (d, id) = device()?;
        let mut c = null_mut();
        let r = call!(
            d.0,
            3,
            fn(*const Guid, u32, P, *mut P) -> Hr,
            &CLIENT,
            23,
            null_mut(),
            &mut c
        );
        let c = got(r, c, "音の係")?;
        let mut f = null_mut::<u8>();
        ck(call!(c.0, 8, fn(*mut *mut u8) -> Hr, &mut f), "音の形")?;
        let u = |i: usize| u16::from_le_bytes([*f.add(i), *f.add(i + 1)]);
        let (tag, ch, bits, hz) = (
            u(0),
            u(2) as usize,
            u(14),
            u(4) as u32 | (u(6) as u32) << 16,
        );
        let float = tag == 3 || tag == 0xfffe && u(24) == 3;
        let r = call!(
            c.0,
            3,
            fn(u32, u32, i64, i64, *const u8, *const c_void) -> Hr,
            0,
            0x20000,
            400_000,
            0,
            f,
            null()
        );
        CoTaskMemFree(f.cast());
        ck(r, "音を取り出す")?;
        if ch == 0 || hz < 8000 || !(float && bits == 32 || !float && bits == 16) {
            return Err(format!(
                "この音の形には対応していません（{tag} {ch} {bits} {hz}）"
            ));
        }
        let mut k = null_mut();
        let r = call!(c.0, 14, fn(*const Guid, *mut P) -> Hr, &CAP, &mut k);
        let k = got(r, k, "音の係")?;
        ck(call!(c.0, 10, fn() -> Hr), "音を始める")?;
        let (mut quiet, mut look, mut at) = (0u32, Instant::now(), 0f64);
        let mut v: Vec<[f32; 2]> = vec![[0.0; 2]];
        while !end.load(SeqCst) {
            if look.elapsed() > Duration::from_secs(2) {
                look = Instant::now();
                if device().map(|d| d.1).as_ref() != Ok(&id) {
                    return Ok(true);
                }
            }
            let mut n = 0;
            ck(call!(k.0, 5, fn(*mut u32) -> Hr, &mut n), "音が途切れた")?;
            if n == 0 {
                std::thread::sleep(Duration::from_millis(4));
                continue;
            }
            let (mut p, mut fl) = (null::<u8>(), 0);
            ck(
                call!(
                    k.0,
                    3,
                    fn(*mut *const u8, *mut u32, *mut u32, P, P) -> Hr,
                    &mut p,
                    &mut n,
                    &mut fl,
                    null_mut(),
                    null_mut()
                ),
                "音が途切れた",
            )?;
            let mut loud = false;
            let val = |i: usize, c: usize| {
                if fl & 2 != 0 {
                    0.0
                } else {
                    let o = (i * ch + c.min(ch - 1)) * (bits as usize / 8);
                    if float {
                        p.add(o).cast::<f32>().read_unaligned()
                    } else {
                        p.add(o).cast::<i16>().read_unaligned() as f32 / 32768.0
                    }
                }
            };
            for i in 0..n as usize {
                let mut s = [val(i, 0), val(i, 1)];
                if ch >= 6 {
                    let m = val(i, 2) * 0.7;
                    s[0] = (s[0] + m + val(i, 4) * 0.7) * 0.6;
                    s[1] = (s[1] + m + val(i, 5) * 0.7) * 0.6
                }
                loud |= s[0].abs() + s[1].abs() > 1e-5;
                v.push(s)
            }
            call!(k.0, 4, fn(u32) -> Hr, n);
            quiet = if loud { 0 } else { quiet.saturating_add(n) };
            let step = hz as f64 / 48000.0;
            let mut o: Vec<i16> = Vec::new();
            while at + 1.0 < v.len() as f64 {
                let i = at as usize;
                let t = (at - i as f64) as f32;
                for c in 0..2 {
                    o.push(
                        ((v[i][c] * (1.0 - t) + v[i + 1][c] * t) * 32767.0).clamp(-32768.0, 32767.0)
                            as i16,
                    )
                }
                at += step
            }
            let cut = (at as usize).min(v.len() - 1);
            v.drain(..cut);
            at -= cut as f64;
            if quiet < hz
                && !match &mut aac {
                    Some(a) => a.put(&o, &mut |d| out(12, d))?,
                    None => wave.put(&o, &mut |d| out(13, d)),
                }
            {
                return Ok(false);
            }
        } // 1 秒より長い無音は送らない
        call!(c.0, 11, fn() -> Hr);
        Ok(false)
    }
}
