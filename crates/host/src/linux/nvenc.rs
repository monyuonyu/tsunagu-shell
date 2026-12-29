//! NVIDIA の圧縮の回路（NVENC）で H.264 に圧縮する。ドライバーに付いてくる窓口（libcuda・libnvidia-encode）だけを直接呼ぶ。無い機械では Err を返す
//! 構造の並びと番号は、公開の定義 nvEncodeAPI.h の 11.1（ドライバー 470 以降で動く）を C で測って確かめた。使い方は circuit::Enc と同じ
use crate::circuit::{put4, P, R};
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    ptr::null_mut,
    sync::OnceLock,
};
extern "C" {
    fn dlopen(n: *const c_char, f: c_int) -> P;
    fn dlsym(h: P, n: *const c_char) -> P;
}
/// v は、表（NV_ENCODE_API_FUNCTION_LIST）
struct Api {
    v: Vec<u8>,
    push: unsafe extern "C" fn(P) -> c_int,
    pop: unsafe extern "C" fn(*mut P) -> c_int,
    made: unsafe extern "C" fn(*mut P, u32, c_int) -> c_int,
    drop: unsafe extern "C" fn(P) -> c_int,
    count: c_int,
}
fn api() -> R<&'static Api> {
    static A: OnceLock<R<Api>> = OnceLock::new();
    A.get_or_init(|| unsafe {
        let open = |n: &str| {
            let c = CString::new(n).unwrap();
            let h = dlopen(c.as_ptr(), 2);
            if h.is_null() {
                Err(format!("NVIDIA の窓口（{n}）がありません"))
            } else {
                Ok(h)
            }
        };
        let get = |h: P, n: &str| {
            let c = CString::new(n).unwrap();
            let p = dlsym(h, c.as_ptr());
            if p.is_null() {
                Err(format!("NVIDIA の窓口に {n} がありません"))
            } else {
                Ok(p)
            }
        };
        let (c, e) = (open("libcuda.so.1")?, open("libnvidia-encode.so.1")?);
        type F<A> = unsafe extern "C" fn(A) -> c_int;
        let init: F<u32> = std::mem::transmute(get(c, "cuInit")?);
        let n: F<*mut c_int> = std::mem::transmute(get(c, "cuDeviceGetCount")?);
        let mut count = 0;
        if init(0) != 0 || n(&mut count) != 0 || count < 1 {
            return Err("NVIDIA の GPU がありません".into());
        }
        let list: F<*mut u8> = std::mem::transmute(get(e, "NvEncodeAPICreateInstance")?);
        let mut v = vec![0u8; 2552];
        put4(&mut v, 0, 0x7102_000b);
        let r = list(v.as_mut_ptr());
        if r != 0 {
            return Err(format!("NVENC: 窓口 {r}（ドライバーが古いようです）"));
        }
        Ok(Api {
            v,
            count,
            push: std::mem::transmute::<P, unsafe extern "C" fn(P) -> c_int>(get(
                c,
                "cuCtxPushCurrent_v2",
            )?),
            pop: std::mem::transmute::<P, unsafe extern "C" fn(*mut P) -> c_int>(get(
                c,
                "cuCtxPopCurrent_v2",
            )?),
            made: std::mem::transmute::<P, unsafe extern "C" fn(*mut P, u32, c_int) -> c_int>(get(
                c,
                "cuCtxCreate_v2",
            )?),
            drop: std::mem::transmute::<P, unsafe extern "C" fn(P) -> c_int>(get(
                c,
                "cuCtxDestroy_v2",
            )?),
        })
    })
    .as_ref()
    .map_err(String::clone)
}
/// 表の i バイト目にある関数
fn at(i: usize) -> R<P> {
    let p = getp(&api()?.v, i);
    if p.is_null() {
        Err("NVENC: 足りない関数があります".into())
    } else {
        Ok(p)
    }
}
fn getp(b: &[u8], i: usize) -> P {
    usize::from_le_bytes(b[i..i + 8].try_into().unwrap()) as P
}
fn putp(b: &mut [u8], i: usize, p: P) {
    b[i..i + 8].copy_from_slice(&(p as usize).to_le_bytes())
}
fn get4(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
/// 表の関数（第 1 の引数は会話、第 2 は構造か番号）を呼ぶ
unsafe fn call(i: usize, s: P, a: *mut c_void, w: &str) -> R<()> {
    let f: unsafe extern "C" fn(P, *mut c_void) -> c_int = std::mem::transmute(at(i)?);
    let r = f(s, a);
    if r == 0 {
        return Ok(());
    }
    let e: unsafe extern "C" fn(P) -> *const c_char = std::mem::transmute(at(304)?);
    let m = if s.is_null() {
        null_mut()
    } else {
        e(s) as *mut c_char
    };
    let m = if m.is_null() {
        String::new()
    } else {
        CStr::from_ptr(m).to_string_lossy().trim().to_string()
    };
    Err(format!("NVENC: {w} {r} {m}"))
}
fn id(a: u32, b: u16, c: u16, d: u64) -> [u8; 16] {
    let mut o = [0; 16];
    o[..4].copy_from_slice(&a.to_le_bytes());
    o[4..6].copy_from_slice(&b.to_le_bytes());
    o[6..8].copy_from_slice(&c.to_le_bytes());
    o[8..].copy_from_slice(&d.to_be_bytes());
    o
}
pub struct Enc {
    cu: P,
    s: P,
    input: P,
    out: P,
    w: usize,
    h: usize,
    n: u32,
    qp: u32,
    /// 設定（途中で細かさを変えるたびに渡し直す）
    cfg: Vec<u8>,
    init: Vec<u8>,
}
unsafe impl Send for Enc {}
impl Enc {
    /// 大きさは偶数。GPU が何枚かあれば、使えた物
    pub fn new(w: usize, h: usize) -> R<Enc> {
        let n = api()?.count;
        let mut why = String::new();
        for d in 0..n {
            match unsafe { Enc::on(d, w, h) } {
                Ok(e) => return Ok(e),
                Err(e) => why = e,
            }
        }
        Err(why)
    }
    unsafe fn on(dev: c_int, w: usize, h: usize) -> R<Enc> {
        let a = api()?;
        let mut e = Enc {
            cu: null_mut(),
            s: null_mut(),
            input: null_mut(),
            out: null_mut(),
            w,
            h,
            n: 0,
            qp: 26,
            cfg: vec![],
            init: vec![0; 1808],
        };
        // 4 は「待つ間は眠る」（既定だと、CPU を 1 つ使い切って待つ）。作ると、この糸に付くので外しておく
        if (a.made)(&mut e.cu, 4, dev) != 0 {
            e.cu = null_mut();
            return Err("NVIDIA の GPU を開けません".into());
        }
        let mut x = null_mut();
        (a.pop)(&mut x);
        let mut p = vec![0u8; 1552];
        put4(&mut p, 0, 0x7101_000b);
        put4(&mut p, 4, 1);
        putp(&mut p, 8, e.cu);
        put4(&mut p, 24, 0x0100_000b);
        let f: unsafe extern "C" fn(*mut u8, *mut P) -> c_int = std::mem::transmute(at(240)?);
        let r = f(p.as_mut_ptr(), &mut e.s);
        if r != 0 {
            return Err(format!("NVENC: 開けません {r}"));
        }
        let (h264, speed) = (
            id(0x6bc8_2762, 0x4e63, 0x4ca4, 0xaa85_1e50_f321_f6bf),
            id(0x3685_0110, 0x3a07, 0x441f, 0x94d5_3670_631f_91f6),
        );
        let mut p = vec![0u8; 5128];
        put4(&mut p, 0, 0xf104_000b);
        put4(&mut p, 8, 0xf107_000b);
        let f: unsafe extern "C" fn(P, [u8; 16], [u8; 16], u32, *mut u8) -> c_int =
            std::mem::transmute(at(320)?);
        let r = f(e.s, h264, speed, 3, p.as_mut_ptr());
        if r != 0 {
            return Err(format!("NVENC: H.264 に対応していません {r}"));
        }
        let mut c = p[8..8 + 3584].to_vec();
        put4(&mut c, 0, 0xf107_000b);
        c[4..20].copy_from_slice(&id(0xe7cb_c309, 0x4f7a, 0x4b89, 0xaf2a_d537_c92b_e310));
        put4(&mut c, 20, u32::MAX);
        put4(&mut c, 24, 1);
        put4(&mut c, 44, 0);
        for i in 0..3 {
            put4(&mut c, 48 + i * 4, 26)
        }
        // H.264 の設定: 頭（SPS・PPS）は前に頼らない絵ごとに付ける・参照は 1 枚・1 枚 1 切れ・色は 709（16〜235）・並べ替えをしないと書いておく
        let k = 168;
        let fl = get4(&c, k) as u32;
        put4(&mut c, k, fl & !(1 << 6 | 1 << 7) | 1 << 12);
        put4(&mut c, k + 8, u32::MAX);
        put4(&mut c, k + 60, 1);
        put4(&mut c, k + 64, 3);
        put4(&mut c, k + 68, 1);
        put4(&mut c, k + 192, 1);
        let u = k + 72;
        for (i, v) in [
            (8, 1),
            (12, 5),
            (16, 0),
            (20, 1),
            (24, 1),
            (28, 1),
            (32, 1),
            (48, 1),
        ] {
            put4(&mut c, u + i, v)
        }
        e.cfg = c;
        let i = &mut e.init;
        put4(i, 0, 0xf105_000b);
        i[4..20].copy_from_slice(&h264);
        i[20..36].copy_from_slice(&speed);
        for (o, v) in [
            (36, w),
            (40, h),
            (44, w),
            (48, h),
            (52, 60),
            (56, 1),
            (64, 1),
            (96, w),
            (100, h),
            (136, 3),
        ] {
            put4(i, o, v as u32)
        }
        putp(i, 88, e.cfg.as_mut_ptr().cast());
        call(96, e.s, e.init.as_mut_ptr().cast(), "用意")?;
        let mut b = vec![0u8; 776];
        put4(&mut b, 0, 0x7101_000b);
        put4(&mut b, 4, w as u32);
        put4(&mut b, 8, h as u32);
        put4(&mut b, 16, 1);
        call(104, e.s, b.as_mut_ptr().cast(), "絵の置き場")?;
        e.input = getp(&b, 24);
        let mut b = vec![0u8; 776];
        put4(&mut b, 0, 0x7101_000b);
        call(120, e.s, b.as_mut_ptr().cast(), "出口")?;
        e.out = getp(&b, 16);
        Ok(e)
    }
    pub fn fresh(&self) -> bool {
        self.n == 0
    }
    /// circuit::split で、明るさと色に分けた絵（幅・高さは 16 の倍数まで広げてある）
    pub fn load_split(&mut self, v: &[u8]) -> R<()> {
        let (ww, hh) = (self.w.div_ceil(16) * 16, self.h.div_ceil(16) * 16);
        if v.len() != ww * hh * 3 / 2 {
            return Err("絵の大きさが合いません".into());
        }
        unsafe {
            let mut l = vec![0u8; 1544];
            put4(&mut l, 0, 0x7101_000b);
            putp(&mut l, 8, self.input);
            call(160, self.s, l.as_mut_ptr().cast(), "絵を渡す")?;
            let (to, st) = (getp(&l, 16).cast::<u8>(), get4(&l, 24));
            for y in 0..self.h + self.h / 2 {
                let from = if y < self.h { y } else { hh + y - self.h } * ww;
                std::ptr::copy_nonoverlapping(v.as_ptr().add(from), to.add(y * st), self.w)
            }
            call(168, self.s, self.input, "絵を渡す")
        }
    }
    /// 渡してある絵を圧縮する。戻りは Annex B の 1 枚
    pub fn go(&mut self, qp: u32, key: bool) -> R<Vec<u8>> {
        let qp = qp.clamp(12, 48);
        unsafe {
            if qp != self.qp {
                for i in 0..3 {
                    put4(&mut self.cfg, 48 + i * 4, qp)
                }
                let mut r = vec![0u8; 1824];
                put4(&mut r, 0, 0xf101_000b);
                r[8..8 + 1808].copy_from_slice(&self.init);
                call(264, self.s, r.as_mut_ptr().cast(), "細かさ")?;
                self.qp = qp
            }
            let key = key || self.n == 0;
            let mut q = vec![0u8; 3344];
            put4(&mut q, 0, 0xf104_000b);
            for (o, v) in [
                (4, self.w as u32),
                (8, self.h as u32),
                (12, self.w as u32),
                (16, if key { 6 } else { 0 }),
                (20, self.n),
                (64, 1),
                (68, 1),
            ] {
                put4(&mut q, o, v)
            }
            q[24..32].copy_from_slice(&(self.n as u64).to_le_bytes());
            putp(&mut q, 40, self.input);
            putp(&mut q, 48, self.out);
            call(136, self.s, q.as_mut_ptr().cast(), "圧縮")?;
            let mut l = vec![0u8; 1544];
            put4(&mut l, 0, 0x7101_000b);
            putp(&mut l, 8, self.out);
            call(144, self.s, l.as_mut_ptr().cast(), "受け取る")?;
            let o = std::slice::from_raw_parts(getp(&l, 56).cast::<u8>(), get4(&l, 36)).to_vec();
            call(152, self.s, self.out, "受け取る")?;
            self.n = self.n.wrapping_add(1).max(1);
            Ok(o)
        }
    }
}
impl Drop for Enc {
    fn drop(&mut self) {
        let Ok(a) = api() else { return };
        unsafe {
            if !self.s.is_null() {
                if !self.input.is_null() {
                    let _ = call(112, self.s, self.input, "");
                }
                if !self.out.is_null() {
                    let _ = call(128, self.s, self.out, "");
                }
                if let Ok(f) = at(224) {
                    let f: unsafe extern "C" fn(P) -> c_int = std::mem::transmute(f);
                    f(self.s);
                }
            }
            if !self.cu.is_null() {
                (a.push)(self.cu);
                let mut x = null_mut();
                (a.pop)(&mut x);
                (a.drop)(self.cu);
            }
        }
    }
}
