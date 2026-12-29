//! 試験のときだけ: 部品を C の形で外に出し、p-kernel の C と OpenSSL と突き合わせる
use crate::*;
unsafe fn r<'a>(p: *const u8, n: usize) -> &'a [u8] {
    if n == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(p, n) }
    }
}
unsafe fn w<'a>(p: *mut u8, n: usize) -> &'a mut [u8] {
    if n == 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(p, n) }
    }
}
macro_rules! a {
    ($p:expr, $n:expr) => {
        unsafe { r($p, $n) }.try_into().unwrap()
    };
}
macro_rules! o {
    ($p:expr, $v:expr) => {{
        let v = $v;
        unsafe { w($p, v.len()) }.copy_from_slice(&v)
    }};
}
#[no_mangle]
pub unsafe extern "C" fn t_hash(k: i32, d: *const u8, n: usize, out: *mut u8) {
    let d = unsafe { r(d, n) };
    match k {
        0 => o!(out, hash::sha512(&[d])),
        1 => o!(out, hash::sha3_256(&[d])),
        2 => o!(out, hash::sha3_512(&[d])),
        _ => o!(out, hash::shake256::<300>(&[d])),
    }
}
#[no_mangle]
pub unsafe extern "C" fn t_hkdf(
    s: *const u8,
    sn: usize,
    i: *const u8,
    n: usize,
    f: *const u8,
    fl: usize,
    out: *mut u8,
) {
    o!(
        out,
        hash::hkdf512::<200>(unsafe { r(s, sn) }, &[unsafe { r(i, n) }], unsafe {
            r(f, fl)
        })
    )
}
#[no_mangle]
pub unsafe extern "C" fn t_seal(
    k: *const u8,
    nn: *const u8,
    ad: *const u8,
    al: usize,
    d: *mut u8,
    n: usize,
    t: *mut u8,
) {
    o!(
        t,
        chapoly::seal(a!(k, 32), a!(nn, 12), unsafe { r(ad, al) }, unsafe {
            w(d, n)
        })
    )
}
#[no_mangle]
pub unsafe extern "C" fn t_open(
    k: *const u8,
    nn: *const u8,
    ad: *const u8,
    al: usize,
    d: *mut u8,
    n: usize,
    t: *const u8,
) -> i32 {
    chapoly::open(
        a!(k, 32),
        a!(nn, 12),
        unsafe { r(ad, al) },
        unsafe { w(d, n) },
        a!(t, 16),
    ) as i32
}
#[no_mangle]
pub unsafe extern "C" fn t_x(k: *const u8, u: *const u8, out: *mut u8) -> i32 {
    match curve::x25519(a!(k, 32), a!(u, 32)) {
        Some(v) => {
            o!(out, v);
            1
        }
        None => 0,
    }
}
#[no_mangle]
pub unsafe extern "C" fn t_edpub(s: *const u8, out: *mut u8) {
    o!(out, curve::ed_pub(a!(s, 32)))
}
#[no_mangle]
pub unsafe extern "C" fn t_edsign(
    s: *const u8,
    p: *const u8,
    m: *const u8,
    n: usize,
    out: *mut u8,
) {
    o!(
        out,
        curve::ed_sign(a!(s, 32), a!(p, 32), unsafe { r(m, n) })
    )
}
#[no_mangle]
pub unsafe extern "C" fn t_edver(p: *const u8, m: *const u8, n: usize, s: *const u8) -> i32 {
    curve::ed_verify(a!(p, 32), unsafe { r(m, n) }, a!(s, 64)) as i32
}
#[no_mangle]
pub unsafe extern "C" fn mlkem_keygen(d: *const u8, z: *const u8, ek: *mut u8, dk: *mut u8) {
    let (e, d) = mlkem::keygen(a!(d, 32), a!(z, 32));
    o!(ek, e);
    o!(dk, d)
}
#[no_mangle]
pub unsafe extern "C" fn mlkem_encaps(
    ek: *const u8,
    m: *const u8,
    ct: *mut u8,
    ss: *mut u8,
) -> i32 {
    match mlkem::encaps(a!(ek, mlkem::EK), a!(m, 32)) {
        Some((c, s)) => {
            o!(ct, c);
            o!(ss, s);
            0
        }
        None => -1,
    }
}
#[no_mangle]
pub unsafe extern "C" fn mlkem_decaps(dk: *const u8, ct: *const u8, ss: *mut u8) {
    o!(ss, mlkem::decaps(a!(dk, mlkem::DK), a!(ct, mlkem::CT)))
}
#[no_mangle]
pub unsafe extern "C" fn mldsa_keygen(s: *const u8, pk: *mut u8, sk: *mut u8) {
    let (p, s) = mldsa::keygen(a!(s, 32));
    o!(pk, p);
    o!(sk, s)
}
#[no_mangle]
pub unsafe extern "C" fn mldsa_sign(
    sk: *const u8,
    rnd: *const u8,
    m: *const u8,
    n: usize,
    sig: *mut u8,
) -> i32 {
    o!(
        sig,
        mldsa::sign(a!(sk, mldsa::SK), a!(rnd, 32), unsafe { r(m, n) })
    );
    0
}
#[no_mangle]
pub unsafe extern "C" fn mldsa_verify(
    pk: *const u8,
    m: *const u8,
    n: usize,
    sig: *const u8,
) -> i32 {
    if mldsa::verify(a!(pk, mldsa::PK), unsafe { r(m, n) }, a!(sig, mldsa::SIG)) {
        0
    } else {
        -1
    }
}
