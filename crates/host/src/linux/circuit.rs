//! 画像処理の回路で H.264 に圧縮する（Intel ほか）。回路の窓口 libva だけを直接呼ぶ。無い機械では Err を返し、呼ぶ側は JPEG に戻る
//! 頭（SPS・PPS・スライス）は自分で書いて渡す。細かさ（qp）は 1 枚ごとに変えられる。並びは libva 2.20 の定義で確かめた
use std::{
    ffi::{c_char, c_int, c_void, CString},
    os::fd::AsRawFd,
    ptr::null_mut,
    sync::OnceLock,
};
pub type P = *mut c_void;
pub type R<T> = Result<T, String>;
extern "C" {
    fn dlopen(n: *const c_char, f: c_int) -> P;
    fn dlsym(h: P, n: *const c_char) -> P;
}
macro_rules! api { ($($n:ident($($t:ty),*);)*) => { #[allow(non_snake_case)] pub struct Api { pub vaGetDisplayDRM: unsafe extern "C" fn(c_int) -> P, $(pub $n: unsafe extern "C" fn($($t),*) -> c_int),* } impl Api { fn load() -> Option<Api> { unsafe { let open = |n: &str| { let n = CString::new(n).unwrap(); let h = dlopen(n.as_ptr(), 2); (!h.is_null()).then_some(h) }; let (a, b) = (open("libva.so.2")?, open("libva-drm.so.2")?); let get = |h: P, n: &str| { let n = CString::new(n).unwrap(); let p = dlsym(h, n.as_ptr()); (!p.is_null()).then_some(p) }; Some(Api { vaGetDisplayDRM: std::mem::transmute::<P, unsafe extern "C" fn(c_int) -> P>(get(b, "vaGetDisplayDRM")?), $($n: std::mem::transmute::<P, unsafe extern "C" fn($($t),*) -> c_int>(get(a, stringify!($n))?)),* }) } } } } }
api! { vaInitialize(P, *mut c_int, *mut c_int); vaTerminate(P); vaCreateConfig(P, c_int, c_int, *mut [u32; 2], c_int, *mut u32); vaDestroyConfig(P, u32); vaGetConfigAttributes(P, c_int, c_int, *mut [u32; 2], c_int); vaCreateSurfaces(P, u32, u32, u32, *mut u32, u32, P, u32); vaDestroySurfaces(P, *mut u32, c_int); vaCreateContext(P, u32, c_int, c_int, c_int, *mut u32, c_int, *mut u32); vaDestroyContext(P, u32); vaCreateBuffer(P, u32, c_int, u32, u32, *const c_void, *mut u32); vaDestroyBuffer(P, u32); vaBeginPicture(P, u32, u32); vaRenderPicture(P, u32, *mut u32, c_int); vaEndPicture(P, u32); vaSyncSurface(P, u32); vaMapBuffer(P, u32, *mut P); vaUnmapBuffer(P, u32); vaCreateImage(P, *mut u8, c_int, c_int, *mut u8); vaDestroyImage(P, u32); vaPutImage(P, u32, u32, c_int, c_int, u32, u32, c_int, c_int, u32, u32); vaGetImage(P, u32, c_int, c_int, u32, u32, u32); }
/// この機械の回路が使えるか（1 度だけ試す）
pub fn ready() -> bool {
    which() != 0
}
/// 0 使えない・1 libva（Intel・AMD など）・2 NVENC（NVIDIA）。libva から順に試す
fn which() -> u8 {
    static Y: OnceLock<u8> = OnceLock::new();
    *Y.get_or_init(|| {
        std::env::set_var("LIBVA_MESSAGING_LEVEL", "0");
        let mut why = vec![];
        for (k, n) in [(1, "libva"), (2, "NVENC")] {
            match check(k) {
                Ok(()) => {
                    eprintln!("動画の回路: 使えます（H.264・{n}）");
                    return k;
                }
                Err(e) => why.push(e),
            }
        }
        eprintln!(
            "動画の回路: 使わずに、JPEG だけで送ります（{}）",
            why.join("・")
        );
        0
    })
}
/// どちらかの回路
pub enum Any {
    Va(Enc),
    Nv(crate::nvenc::Enc),
}
impl Any {
    /// 使えると分かっている方で用意する
    pub fn new(w: usize, h: usize) -> R<Any> {
        Any::by(which(), w, h)
    }
    pub fn by(k: u8, w: usize, h: usize) -> R<Any> {
        match k {
            1 => Enc::new(w, h).map(Any::Va),
            2 => crate::nvenc::Enc::new(w, h).map(Any::Nv),
            _ => Err("使える回路がありません".into()),
        }
    }
    pub fn fresh(&self) -> bool {
        match self {
            Any::Va(e) => e.fresh(),
            Any::Nv(e) => e.fresh(),
        }
    }
    pub fn load_split(&mut self, v: &[u8]) -> R<()> {
        match self {
            Any::Va(e) => e.load_split(v),
            Any::Nv(e) => e.load_split(v),
        }
    }
    pub fn go(&mut self, qp: u32, key: bool) -> R<Vec<u8>> {
        match self {
            Any::Va(e) => e.go(qp, key),
            Any::Nv(e) => e.go(qp, key),
        }
    }
}
/// 本当に使えるか。2 枚（前に頼らない絵・頼る絵）を圧縮して開き、元の絵と比べる。知らない GPU が、崩れた絵を黙って出すことがあるため。開く回路の無い機械では、圧縮できることだけを見る
fn check(k: u8) -> R<()> {
    let (w, h) = (640, 368);
    let mut e = Any::by(k, w, h)?;
    let mut s = vec![];
    let pic = |k: usize| -> Vec<u8> {
        (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                let on = (x / 64 + y / 64 + k) % 2 == 0;
                [
                    if on { 200 } else { 40 },
                    (x * 255 / w) as u8,
                    (y * 255 / h) as u8,
                    255,
                ]
            })
            .collect()
    };
    let mut d = crate::uncircuit::Dec::new().ok();
    for k in 0..2 {
        let p = pic(k);
        split(&p, w * 4, (w, h), (w, h), &mut s);
        e.load_split(&s)?;
        let v = e.go(26, k == 0)?;
        if v.len() < 40 {
            return Err("圧縮した物が空です".into());
        }
        if let Some(d) = &mut d {
            d.one(&v)?;
            let o = d.take(w, h)?;
            let off = p
                .chunks_exact(4)
                .zip(o.chunks_exact(4))
                .map(|(a, b)| (0..3).map(|i| a[i].abs_diff(b[i]) as u64).sum::<u64>())
                .sum::<u64>()
                / (w * h * 3) as u64;
            if off > 14 {
                return Err(format!("圧縮した絵が、元と違います（ずれ {off}）"));
            }
        }
    }
    Ok(())
}
/// 頭を書くための、1 ビットずつの入れ物
#[derive(Default)]
struct Bits {
    v: Vec<u8>,
    n: usize,
}
impl Bits {
    fn u(&mut self, x: u32, k: u32) -> &mut Self {
        for i in (0..k).rev() {
            if self.n % 8 == 0 {
                self.v.push(0)
            }
            if x >> i & 1 == 1 {
                *self.v.last_mut().unwrap() |= 128 >> (self.n % 8)
            }
            self.n += 1
        }
        self
    }
    fn ue(&mut self, x: u32) -> &mut Self {
        let k = 32 - (x + 1).leading_zeros();
        self.u(0, k - 1).u(x + 1, k)
    }
    fn se(&mut self, x: i32) -> &mut Self {
        self.ue(if x > 0 {
            x as u32 * 2 - 1
        } else {
            (-x) as u32 * 2
        })
    }
    fn end(&mut self) -> &mut Self {
        self.u(1, 1);
        while self.n % 8 != 0 {
            self.u(0, 1);
        }
        self
    }
}
/// 中に 0 0 1 の並びができないようにする
fn guard(d: &[u8], head: usize) -> Vec<u8> {
    let mut o = d[..head].to_vec();
    let mut z = 0;
    for &b in &d[head..] {
        if z >= 2 && b <= 3 {
            o.push(3);
            z = 0
        }
        o.push(b);
        z = if b == 0 { z + 1 } else { 0 }
    }
    o
}
pub fn put4(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes())
}
pub fn put2(b: &mut [u8], i: usize, v: usize) {
    b[i..i + 2].copy_from_slice(&(v as u16).to_le_bytes())
}
pub fn api() -> Option<&'static Api> {
    static A: OnceLock<Option<Api>> = OnceLock::new();
    A.get_or_init(Api::load).as_ref()
}
/// 画像処理の回路は、1 台に 2 つ以上あることも、1 つも無いこともある。順に試して、使えた物を返す
pub fn each<T>(f: impl Fn(std::fs::File) -> R<T>) -> R<T> {
    let mut v: Vec<_> = std::fs::read_dir("/dev/dri")
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("renderD"))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    let mut why = "画像処理の回路が見つかりません".to_string();
    for p in v {
        match std::fs::File::options()
            .read(true)
            .write(true)
            .open(&p)
            .map_err(|e| format!("回路を開けません（{e}）"))
            .and_then(&f)
        {
            Ok(x) => return Ok(x),
            Err(e) => why = e,
        }
    }
    Err(why)
}
pub struct Enc {
    d: P,
    _f: std::fs::File,
    cfg: u32,
    ctx: u32,
    /// 入れる絵 1 枚と、参照に使う 2 枚
    surf: [u32; 3],
    img: [u8; 120],
    out: u32,
    w: usize,
    h: usize,
    mw: usize,
    mh: usize,
    n: u32,
    idr: u32,
    last: usize,
    sps: Vec<u8>,
    pps: Vec<u8>,
}
unsafe impl Send for Enc {}
const BASE: i32 = 26;
impl Enc {
    /// 大きさは偶数
    pub fn new(w: usize, h: usize) -> R<Enc> {
        each(|f| Enc::on(f, w, h))
    }
    fn on(f: std::fs::File, w: usize, h: usize) -> R<Enc> {
        let a = api().ok_or("回路の窓口（libva）がありません")?;
        let ck = |r: c_int, w: &str| {
            if r == 0 {
                Ok(())
            } else {
                Err(format!("回路: {w} {r}"))
            }
        };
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
            let (mw, mh) = (w.div_ceil(16), h.div_ceil(16));
            let mut e = Enc {
                d,
                _f: f,
                cfg: u32::MAX,
                ctx: u32::MAX,
                surf: [u32::MAX; 3],
                img: [0; 120],
                out: u32::MAX,
                w,
                h,
                mw,
                mh,
                n: 0,
                idr: 0,
                last: 1,
                sps: vec![],
                pps: vec![],
            };
            let mut found = Err("回路: 使える口がありません".to_string());
            for ep in [8, 6] {
                let mut at = [[0u32, 1], [5, 0], [10, 0]];
                if (a.vaGetConfigAttributes)(d, 7, ep, at.as_mut_ptr(), 2) != 0
                    || at[0][1] & 0x8000_0000 != 0
                    || at[0][1] & 1 == 0
                {
                    continue;
                }
                let mut at = [[0u32, 1], [5, 0x10], [10, 7]];
                found = ck(
                    (a.vaCreateConfig)(d, 7, ep, at.as_mut_ptr(), 3, &mut e.cfg),
                    "設定",
                );
                if found.is_ok() {
                    break;
                }
            }
            found?;
            ck(
                (a.vaCreateSurfaces)(
                    d,
                    1,
                    mw as u32 * 16,
                    mh as u32 * 16,
                    e.surf.as_mut_ptr(),
                    3,
                    null_mut(),
                    0,
                ),
                "絵の置き場",
            )?;
            ck(
                (a.vaCreateContext)(
                    d,
                    e.cfg,
                    mw as i32 * 16,
                    mh as i32 * 16,
                    1,
                    e.surf.as_mut_ptr(),
                    3,
                    &mut e.ctx,
                ),
                "用意",
            )?;
            let mut fm = [0u8; 48];
            put4(&mut fm, 0, 0x3231564e);
            put4(&mut fm, 4, 1);
            put4(&mut fm, 8, 12);
            ck(
                (a.vaCreateImage)(
                    d,
                    fm.as_mut_ptr(),
                    mw as i32 * 16,
                    mh as i32 * 16,
                    e.img.as_mut_ptr(),
                ),
                "絵の入れ物",
            )?;
            ck(
                (a.vaCreateBuffer)(
                    d,
                    e.ctx,
                    21,
                    (mw * mh * 400 + 4096) as u32,
                    1,
                    null_mut(),
                    &mut e.out,
                ),
                "出口",
            )?;
            let mut s = Bits::default();
            s.u(0x67, 8)
                .u(100, 8)
                .u(0, 8)
                .u(51, 8)
                .ue(0)
                .ue(1)
                .ue(0)
                .ue(0)
                .u(0, 1)
                .u(0, 1)
                .ue(4)
                .ue(2)
                .ue(1)
                .u(0, 1)
                .ue(mw as u32 - 1)
                .ue(mh as u32 - 1)
                .u(1, 1)
                .u(1, 1);
            let (cr, cb) = ((mw * 16 - w) / 2, (mh * 16 - h) / 2);
            s.u((cr + cb > 0) as u32, 1);
            if cr + cb > 0 {
                s.ue(0).ue(cr as u32).ue(0).ue(cb as u32);
            }
            // 色は 709（16〜235）。並べ替えをしない・溜めないと書いておく（書かないと、開く側が何枚か溜めることがある）
            s.u(1, 1)
                .u(0, 1)
                .u(0, 1)
                .u(1, 1)
                .u(5, 3)
                .u(0, 1)
                .u(1, 1)
                .u(1, 8)
                .u(1, 8)
                .u(1, 8)
                .u(0, 1)
                .u(0, 1)
                .u(0, 1)
                .u(0, 1)
                .u(0, 1)
                .u(1, 1)
                .u(1, 1)
                .ue(0)
                .ue(0)
                .ue(11)
                .ue(11)
                .ue(0)
                .ue(1)
                .end();
            e.sps = [&[0, 0, 0, 1][..], &guard(&s.v, 1)].concat();
            let mut p = Bits::default();
            p.u(0x68, 8)
                .ue(0)
                .ue(0)
                .u(1, 1)
                .u(0, 1)
                .ue(0)
                .ue(0)
                .ue(0)
                .u(0, 1)
                .u(0, 2)
                .se(BASE - 26)
                .se(0)
                .se(0)
                .u(1, 1)
                .u(0, 1)
                .u(0, 1)
                .u(1, 1)
                .u(0, 1)
                .se(0)
                .end();
            e.pps = [&[0, 0, 0, 1][..], &guard(&p.v, 1)].concat();
            Ok(e)
        }
    }
    /// まだ 1 枚も出していない（次は、前に頼らない絵になる）
    pub fn fresh(&self) -> bool {
        self.n == 0
    }
    /// もう明るさと色に分けてある絵（split で作った物）を渡す
    pub fn load_split(&mut self, v: &[u8]) -> R<()> {
        let a = api().unwrap();
        let d = self.d;
        let ck = |r: c_int, w: &str| {
            if r == 0 {
                Ok(())
            } else {
                Err(format!("回路: {w} {r}"))
            }
        };
        let (ww, hh) = (self.mw * 16, self.mh * 16);
        if v.len() != ww * hh * 3 / 2 {
            return Err("絵の大きさが合いません".into());
        }
        let g = |i: usize| u32::from_le_bytes(self.img[i..i + 4].try_into().unwrap()) as usize;
        unsafe {
            let mut p = null_mut();
            ck((a.vaMapBuffer)(d, g(52) as u32, &mut p), "絵を渡す")?;
            for y in 0..hh * 3 / 2 {
                let at = if y < hh {
                    g(80) + y * g(68)
                } else {
                    g(84) + (y - hh) * g(72)
                };
                std::ptr::copy_nonoverlapping(v.as_ptr().add(y * ww), p.cast::<u8>().add(at), ww)
            }
            ck((a.vaUnmapBuffer)(d, g(52) as u32), "絵を渡す")?;
            ck(
                (a.vaPutImage)(
                    d,
                    self.surf[0],
                    g(0) as u32,
                    0,
                    0,
                    ww as u32,
                    hh as u32,
                    0,
                    0,
                    ww as u32,
                    hh as u32,
                ),
                "絵を置く",
            )
        }
    }
    /// 渡してある絵を圧縮する
    pub fn go(&mut self, qp: u32, key: bool) -> R<Vec<u8>> {
        let a = api().unwrap();
        let d = self.d;
        let ck = |r: c_int, w: &str| {
            if r == 0 {
                Ok(())
            } else {
                Err(format!("回路: {w} {r}"))
            }
        };
        let key = key || self.n == 0;
        if key {
            self.n = 0;
            self.idr ^= 1
        }
        let (hh, ww) = (self.mh * 16, self.mw * 16);
        unsafe {
            let cur = self.last ^ 3;
            let (now, was) = (self.surf[cur], self.surf[self.last]);
            let fnum = self.n % 256;
            let pic = |b: &mut [u8], i: usize, id: u32, n: u32, fl: u32, poc: u32| {
                put4(b, i, id);
                put4(b, i + 4, n);
                put4(b, i + 8, fl);
                put4(b, i + 12, poc);
                put4(b, i + 16, poc)
            };
            let mut seq = vec![0u8; 1132];
            seq[1] = 51;
            put4(&mut seq, 4, 0x7fff_ffff);
            put4(&mut seq, 8, 0x7fff_ffff);
            put4(&mut seq, 12, 1);
            put4(&mut seq, 20, 1);
            put2(&mut seq, 24, self.mw);
            put2(&mut seq, 26, self.mh);
            put4(&mut seq, 28, 1 | 1 << 2 | 1 << 5 | 4 << 6 | 2 << 10);
            if (ww, hh) != (self.w, self.h) {
                seq[1068] = 1;
                put4(&mut seq, 1076, ((ww - self.w) / 2) as u32);
                put4(&mut seq, 1084, ((hh - self.h) / 2) as u32)
            }
            let mut pp = vec![0u8; 648];
            pic(&mut pp, 0, now, fnum, 8, self.n * 2);
            for i in 0..16 {
                pic(&mut pp, 36 + i * 36, u32::MAX, 0, 1, 0)
            }
            if !key {
                pic(&mut pp, 36, was, (self.n - 1) % 256, 8, (self.n - 1) * 2)
            }
            put4(&mut pp, 612, self.out);
            put2(&mut pp, 620, fnum as usize);
            pp[622] = BASE as u8;
            put4(&mut pp, 628, key as u32 | 1 << 1 | 1 << 3 | 1 << 8 | 1 << 9);
            let q = qp.clamp(12, 48) as i32 - BASE;
            let mut sl = vec![0u8; 3140];
            put4(&mut sl, 4, (self.mw * self.mh) as u32);
            put4(&mut sl, 8, u32::MAX);
            sl[12] = if key { 2 } else { 0 };
            put2(&mut sl, 14, self.idr as usize);
            for i in 0..64 {
                pic(&mut sl, 36 + i * 36, u32::MAX, 0, 1, 0)
            }
            if !key {
                pic(&mut sl, 36, was, (self.n - 1) % 256, 8, (self.n - 1) * 2)
            }
            sl[3119] = q as i8 as u8;
            let mut b = Bits::default();
            b.u(if key { 0x65 } else { 0x61 }, 8)
                .ue(0)
                .ue(if key { 7 } else { 5 })
                .ue(0)
                .u(fnum, 8);
            if key {
                b.ue(self.idr).u(0, 2);
            } else {
                b.u(0, 1).u(0, 1).u(0, 1).ue(0);
            }
            b.se(q).ue(0).se(0).se(0);
            let bits = b.n + 32;
            let head = [&[0, 0, 0, 1][..], &b.v].concat();
            let mut ids: Vec<u32> = vec![];
            let mut mk = |k: c_int, v: &[u8]| -> R<()> {
                let mut id = 0;
                ck(
                    (a.vaCreateBuffer)(
                        d,
                        self.ctx,
                        k,
                        v.len() as u32,
                        1,
                        v.as_ptr().cast(),
                        &mut id,
                    ),
                    "頼みを作る",
                )?;
                ids.push(id);
                Ok(())
            };
            let pack = |t: u32, n: usize, em: u8| {
                let mut h = vec![0u8; 28];
                put4(&mut h, 0, t);
                put4(&mut h, 4, n as u32);
                h[8] = em;
                h
            };
            let r = (|| {
                mk(22, &seq)?;
                mk(23, &pp)?;
                if key {
                    mk(25, &pack(1, self.sps.len() * 8, 1))?;
                    mk(26, &self.sps)?;
                    mk(25, &pack(2, self.pps.len() * 8, 1))?;
                    mk(26, &self.pps)?;
                }
                mk(25, &pack(3, bits, 0))?;
                mk(26, &head)?;
                mk(24, &sl)
            })();
            let go = r.and_then(|_| {
                ck((a.vaBeginPicture)(d, self.ctx, self.surf[0]), "始める")?;
                ck(
                    (a.vaRenderPicture)(d, self.ctx, ids.as_mut_ptr(), ids.len() as i32),
                    "頼む",
                )?;
                ck((a.vaEndPicture)(d, self.ctx), "動かす")?;
                ck((a.vaSyncSurface)(d, self.surf[0]), "待つ")
            });
            for i in ids {
                (a.vaDestroyBuffer)(d, i);
            }
            go?;
            let mut m = null_mut();
            ck((a.vaMapBuffer)(d, self.out, &mut m), "受け取る")?;
            let mut o = vec![];
            let mut s = m.cast::<u8>();
            while !s.is_null() {
                let n = s.cast::<u32>().read() as usize;
                let st = s.add(8).cast::<u32>().read();
                if st & 0x8000 != 0 {
                    (a.vaUnmapBuffer)(d, self.out);
                    return Err("回路: 入りきりません".into());
                }
                o.extend_from_slice(std::slice::from_raw_parts(
                    s.add(16).cast::<*const u8>().read(),
                    n,
                ));
                s = s.add(24).cast::<*mut u8>().read()
            }
            (a.vaUnmapBuffer)(d, self.out);
            self.last = cur;
            self.n += 1;
            Ok(o)
        }
    }
}
impl Drop for Enc {
    fn drop(&mut self) {
        let Some(a) = api() else { return };
        unsafe {
            let i = u32::from_le_bytes(self.img[..4].try_into().unwrap());
            if self.out != u32::MAX {
                (a.vaDestroyBuffer)(self.d, self.out);
                (a.vaDestroyImage)(self.d, i);
            }
            if self.ctx != u32::MAX {
                (a.vaDestroyContext)(self.d, self.ctx);
            }
            if self.surf[0] != u32::MAX {
                (a.vaDestroySurfaces)(self.d, self.surf.as_mut_ptr(), 3);
            }
            if self.cfg != u32::MAX {
                (a.vaDestroyConfig)(self.d, self.cfg);
            }
            (a.vaTerminate)(self.d);
        }
    }
}
/// BGRX の絵を、(w, h) に合わせて明るさと色に分ける。load_split に渡す形
pub fn split(
    px: &[u8],
    st: usize,
    (sw, sh): (usize, usize),
    (w, h): (usize, usize),
    o: &mut Vec<u8>,
) {
    let (ww, hh) = (w.div_ceil(16) * 16, h.div_ceil(16) * 16);
    o.resize(ww * hh * 3 / 2, 0);
    let (y, c) = o.split_at_mut(ww * hh);
    nv12(px, st, sw, sh, (w, h), (ww, hh), (y, ww), (c, ww))
}
/// 絵を (w, h) に合わせ、明るさと色に分けて置く（709・16〜235）。はみ出す分（16 の倍数にするため）は端の色で埋める。手分けして 1 行ずつ
fn nv12(
    px: &[u8],
    st: usize,
    sw: usize,
    sh: usize,
    (w, h): (usize, usize),
    (ww, hh): (usize, usize),
    (y, py): (&mut [u8], usize),
    (c, pc): (&mut [u8], usize),
) {
    let xs: Vec<usize> = (0..ww).map(|x| x.min(w - 1) * sw / w * 4).collect();
    let same = sw == w;
    let n = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4);
    let part = (hh / 2).div_ceil(n);
    std::thread::scope(|s| {
        for (k, (y, c)) in y
            .chunks_mut(py * part * 2)
            .zip(c.chunks_mut(pc * part))
            .enumerate()
        {
            let xs = &xs;
            s.spawn(move || {
                let mut l = [vec![0u8; ww * 4], vec![0u8; ww * 4]];
                for (j, (y, c)) in y.chunks_mut(py * 2).zip(c.chunks_mut(pc)).enumerate() {
                    for (i, l) in l.iter_mut().enumerate() {
                        let v = ((k * part + j) * 2 + i).min(h - 1) * sh / h;
                        let r = &px[v * st..][..sw * 4];
                        if same {
                            l[..w * 4].copy_from_slice(&r[..w * 4]);
                            for x in w..ww {
                                l.copy_within((w - 1) * 4..w * 4, x * 4)
                            }
                        } else {
                            let v = (v + 1).min(sh - 1);
                            let q = &px[v * st..][..sw * 4];
                            for (o, &x) in l.chunks_exact_mut(4).zip(xs) {
                                let z = (x + 4).min(sw * 4 - 4);
                                for c in 0..3 {
                                    o[c] = ((r[x + c] as u32
                                        + r[z + c] as u32
                                        + q[x + c] as u32
                                        + q[z + c] as u32
                                        + 2)
                                        >> 2) as u8
                                }
                            }
                        }
                        for (o, p) in y[i * py..].iter_mut().zip(l.chunks_exact(4)) {
                            *o = ((p[2] as u32 * 47 + p[1] as u32 * 157 + p[0] as u32 * 16 + 4224)
                                >> 8) as u8
                        }
                    }
                    for ((o, a), b) in c
                        .chunks_exact_mut(2)
                        .zip(l[0].chunks_exact(8))
                        .zip(l[1].chunks_exact(8))
                    {
                        let m = |i: usize| {
                            (a[i] as i32 + a[i + 4] as i32 + b[i] as i32 + b[i + 4] as i32 + 2) >> 2
                        };
                        let (b, g, r) = (m(0), m(1), m(2));
                        o[0] = ((-26 * r - 86 * g + 112 * b + 32896) >> 8) as u8;
                        o[1] = ((112 * r - 102 * g - 10 * b + 32896) >> 8) as u8
                    }
                }
            });
        }
    })
}
