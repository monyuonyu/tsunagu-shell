// ML-KEM の中身（FIPS 203）。大きさ K・DU・DV は、読み込む側が決める
use crate::hash::{sha3_256, sha3_512, shake256, Sponge};
const Q: u32 = 3329;
type Poly = [u16; 256];
/// Q で割った商と余り（x < 2^28）。割り算の命令は値で時間が変わる機械があるので、掛け算で出す
const fn dq(x: u32) -> u32 {
    (x as u64 * ((1 << 40) / Q as u64 + 1) >> 40) as u32
}
const fn mq(x: u32) -> u32 {
    x - dq(x) * Q
}
pub const EK: usize = 384 * K + 32;
pub const DK: usize = 768 * K + 96;
pub const CT: usize = 32 * (DU * K + DV);
const fn pw() -> [u16; 256] {
    let mut p = [1u16; 256];
    let mut i = 1;
    while i < 256 {
        p[i] = (p[i - 1] as u32 * 17 % Q) as u16;
        i += 1
    }
    p
}
const fn rev7(i: usize) -> usize {
    (i as u8).reverse_bits() as usize >> 1
}
const fn tab(g: bool) -> [u16; 128] {
    let p = pw();
    let mut t = [0; 128];
    let mut i = 0;
    while i < 128 {
        t[i] = if g { p[2 * rev7(i) + 1] } else { p[rev7(i)] };
        i += 1
    }
    t
}
const Z: [u16; 128] = tab(false);
const G: [u16; 128] = tab(true);
fn ntt(f: &mut Poly) {
    let mut i = 1;
    let mut l = 128;
    while l >= 2 {
        for s in (0..256).step_by(2 * l) {
            let z = Z[i] as u32;
            i += 1;
            for j in s..s + l {
                let t = mq(z * f[j + l] as u32);
                f[j + l] = mq(f[j] as u32 + Q - t) as u16;
                f[j] = mq(f[j] as u32 + t) as u16
            }
        }
        l /= 2
    }
}
fn intt(f: &mut Poly) {
    let mut i = 127;
    let mut l = 2;
    while l <= 128 {
        for s in (0..256).step_by(2 * l) {
            let z = Z[i] as u32;
            i -= 1;
            for j in s..s + l {
                let t = f[j] as u32;
                f[j] = mq(t + f[j + l] as u32) as u16;
                f[j + l] = mq(z * (f[j + l] as u32 + Q - t)) as u16
            }
        }
        l *= 2
    }
    for x in f {
        *x = mq(*x as u32 * 3303) as u16
    }
}
fn muladd(r: &mut Poly, a: &Poly, b: &Poly) {
    for i in 0..128 {
        let (a0, a1, b0, b1) = (
            a[2 * i] as u32,
            a[2 * i + 1] as u32,
            b[2 * i] as u32,
            b[2 * i + 1] as u32,
        );
        r[2 * i] = mq(r[2 * i] as u32 + a0 * b0 + mq(a1 * b1) * G[i] as u32) as u16;
        r[2 * i + 1] = mq(r[2 * i + 1] as u32 + a0 * b1 + a1 * b0) as u16
    }
}
fn add(r: &mut Poly, a: &Poly) {
    for i in 0..256 {
        r[i] = mq(r[i] as u32 + a[i] as u32) as u16
    }
}
fn sample(rho: &[u8], x: usize, y: usize) -> Poly {
    let mut s = Sponge::new(168, 0x1f);
    s.put(rho).put(&[x as u8, y as u8]).end();
    let mut a = [0; 256];
    let mut j = 0;
    let mut b = [0; 168];
    while j < 256 {
        s.get(&mut b);
        for c in b.chunks(3) {
            let d = [
                c[0] as u16 | (c[1] as u16 & 15) << 8,
                c[1] as u16 >> 4 | (c[2] as u16) << 4,
            ];
            for v in d {
                if (v as u32) < Q && j < 256 {
                    a[j] = v;
                    j += 1
                }
            }
        }
    }
    a
}
fn cbd(s: &[u8], n: usize) -> Poly {
    let mut b: [u8; 128] = shake256(&[s, &[n as u8]]);
    let mut a = [0; 256];
    for i in 0..256 {
        let v = (b[i / 2] >> (4 * (i & 1))) as u32;
        a[i] = mq((v & 1) + (v >> 1 & 1) + Q - (v >> 2 & 1) - (v >> 3 & 1)) as u16
    }
    crate::wipe(&mut b);
    a
}
fn enc(o: &mut [u8], a: &Poly, d: usize) {
    o.fill(0);
    for i in 0..256 {
        let mut v = a[i] as u32;
        if d < 12 {
            v = dq((v << d) + Q / 2) & ((1 << d) - 1)
        }
        for b in 0..d {
            o[(i * d + b) / 8] |= ((v >> b & 1) as u8) << ((i * d + b) % 8)
        }
    }
}
fn dec(o: &[u8], d: usize) -> (Poly, bool) {
    let mut a = [0; 256];
    let mut ok = true;
    for i in 0..256 {
        let mut v = 0;
        for b in 0..d {
            v |= ((o[(i * d + b) / 8] >> ((i * d + b) % 8) & 1) as u32) << b
        }
        if d < 12 {
            v = (v * Q + (1 << (d - 1))) >> d
        } else if v >= Q {
            ok = false;
            v -= Q
        }
        a[i] = v as u16
    }
    (a, ok)
}
fn pke(ek: &[u8; EK], m: &[u8; 32], r: &[u8]) -> ([u8; CT], bool) {
    let mut t = [[0; 256]; K];
    let mut y = t;
    let mut ok = true;
    let mut ct = [0; CT];
    let rho = &ek[384 * K..];
    for i in 0..K {
        let (p, o) = dec(&ek[384 * i..384 * (i + 1)], 12);
        t[i] = p;
        ok &= o;
        y[i] = cbd(r, i);
        ntt(&mut y[i])
    }
    for i in 0..K {
        let mut u = [0; 256];
        for j in 0..K {
            muladd(&mut u, &sample(rho, i, j), &y[j])
        }
        intt(&mut u);
        add(&mut u, &cbd(r, K + i));
        enc(&mut ct[32 * DU * i..32 * DU * (i + 1)], &u, DU)
    }
    let mut v = [0; 256];
    for j in 0..K {
        muladd(&mut v, &t[j], &y[j]);
        crate::wipe(&mut y[j])
    }
    intt(&mut v);
    add(&mut v, &cbd(r, 2 * K));
    add(&mut v, &dec(m, 1).0);
    enc(&mut ct[32 * DU * K..], &v, DV);
    (ct, ok)
}
pub fn keygen(d: &[u8; 32], z: &[u8; 32]) -> ([u8; EK], [u8; DK]) {
    let mut g = sha3_512(&[d, &[K as u8]]);
    let (rho, sg) = g.split_at(32);
    let mut ek = [0; EK];
    let mut dk = [0; DK];
    let mut s = [[0; 256]; K];
    for i in 0..K {
        s[i] = cbd(sg, i);
        ntt(&mut s[i]);
        enc(&mut dk[384 * i..384 * (i + 1)], &s[i], 12)
    }
    for i in 0..K {
        let mut t = cbd(sg, K + i);
        ntt(&mut t);
        for j in 0..K {
            muladd(&mut t, &sample(rho, j, i), &s[j])
        }
        enc(&mut ek[384 * i..384 * (i + 1)], &t, 12)
    }
    ek[384 * K..].copy_from_slice(rho);
    dk[384 * K..384 * K + EK].copy_from_slice(&ek);
    dk[768 * K + 32..768 * K + 64].copy_from_slice(&sha3_256(&[&ek]));
    dk[768 * K + 64..].copy_from_slice(z);
    for p in &mut s {
        crate::wipe(p)
    }
    crate::wipe(&mut g);
    (ek, dk)
}
/// 相手の鍵の形が違えば None
pub fn encaps(ek: &[u8; EK], m: &[u8; 32]) -> Option<([u8; CT], [u8; 32])> {
    let mut g = sha3_512(&[m, &sha3_256(&[ek])]);
    let (ct, ok) = pke(ek, m, &g[32..]);
    let s = g[..32].try_into().unwrap();
    crate::wipe(&mut g);
    ok.then_some((ct, s))
}
/// 改ざんされていたら、でたらめな鍵を返す（規格どおり。違いは外から分からない）
pub fn decaps(dk: &[u8; DK], ct: &[u8; CT]) -> [u8; 32] {
    let ek: &[u8; EK] = dk[384 * K..384 * K + EK].try_into().unwrap();
    let mut w = [0; 256];
    for i in 0..K {
        let mut u = dec(&ct[32 * DU * i..32 * DU * (i + 1)], DU).0;
        ntt(&mut u);
        let mut s = dec(&dk[384 * i..384 * (i + 1)], 12).0;
        muladd(&mut w, &s, &u);
        crate::wipe(&mut s)
    }
    intt(&mut w);
    let mut v = dec(&ct[32 * DU * K..], DV).0;
    for i in 0..256 {
        v[i] = mq(v[i] as u32 + Q - w[i] as u32) as u16
    }
    let mut m = [0; 32];
    enc(&mut m, &v, 1);
    let mut g = sha3_512(&[&m, &dk[768 * K + 32..768 * K + 64]]);
    let mut x: [u8; 32] = shake256(&[&dk[768 * K + 64..], ct]);
    let (c2, _) = pke(ek, &m, &g[32..]);
    let mut d = 0u8;
    for i in 0..CT {
        d |= ct[i] ^ c2[i]
    }
    let b = ((core::hint::black_box(d) as u16 + 255) >> 8) as u8;
    let k = 0u8.wrapping_sub(b);
    let mut o = [0; 32];
    for i in 0..32 {
        o[i] = g[i] & !k | x[i] & k
    }
    crate::wipe(&mut w);
    crate::wipe(&mut v);
    crate::wipe(&mut m);
    crate::wipe(&mut g);
    crate::wipe(&mut x);
    o
}
