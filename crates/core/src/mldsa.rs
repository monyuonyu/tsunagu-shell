//! ML-DSA-87（FIPS 204）
use crate::hash::{shake256, Sponge};
const Q: i32 = 8380417;
const K: usize = 8;
const L: usize = 7;
const TAU: usize = 60;
const G1: i32 = 1 << 19;
const G2: i32 = (Q - 1) / 32;
const BETA: i32 = 120;
const OMEGA: usize = 75;
const D: usize = 13;
const CH: usize = 64;
type Poly = [i32; 256];
const ZERO: Poly = [0; 256];
pub const PK: usize = 2592;
pub const SK: usize = 4896;
pub const SIG: usize = 4627;
const Z: [i32; 256] = {
    let mut p = [1i32; 256];
    let mut i = 1;
    while i < 256 {
        p[i] = (p[i - 1] as i64 * 1753 % Q as i64) as i32;
        i += 1
    }
    let mut z = [1; 256];
    i = 1;
    while i < 256 {
        z[i] = p[(i as u8).reverse_bits() as usize];
        i += 1
    }
    z
};
fn pos(a: i32) -> i32 {
    a + (a >> 31 & Q)
}
/// Q = 2^23 - 2^13 + 1 なので、上の桁を 8191 倍して下に足せば縮む。割り算の命令（値で時間が変わる機械がある）は使わない
fn mulq(a: i32, b: i32) -> i32 {
    let mut x = a as u64 * b as u64;
    for _ in 0..3 {
        x = (x >> 23) * 8191 + (x & 0x7fffff)
    }
    pos(x as i32 - Q)
}
fn addq(a: i32, b: i32) -> i32 {
    pos(a + b - Q)
}
fn subq(a: i32, b: i32) -> i32 {
    pos(a - b)
}
fn cen(a: i32) -> i32 {
    a - (((Q - 1) / 2 - a) >> 31 & Q)
}
fn absq(a: i32) -> i32 {
    let a = cen(a);
    let m = a >> 31;
    (a ^ m) - m
}
fn ntt(p: &mut Poly) {
    let mut m = 0;
    let mut l = 128;
    while l > 0 {
        for s in (0..256).step_by(2 * l) {
            m += 1;
            for j in s..s + l {
                let t = mulq(Z[m], p[j + l]);
                p[j + l] = subq(p[j], t);
                p[j] = addq(p[j], t)
            }
        }
        l /= 2
    }
}
fn intt(p: &mut Poly) {
    let mut m = 256;
    let mut l = 1;
    while l < 256 {
        for s in (0..256).step_by(2 * l) {
            m -= 1;
            let z = Q - Z[m];
            for j in s..s + l {
                let t = p[j];
                p[j] = addq(t, p[j + l]);
                p[j + l] = mulq(z, subq(t, p[j + l]))
            }
        }
        l *= 2
    }
    for x in p {
        *x = mulq(*x, 8347681)
    }
}
fn mac(r: &mut Poly, a: &Poly, b: &Poly) {
    for i in 0..256 {
        r[i] = addq(r[i], mulq(a[i], b[i]))
    }
}
fn mul(a: &Poly, b: &Poly) -> Poly {
    let mut r = ZERO;
    mac(&mut r, a, b);
    intt(&mut r);
    r
}
fn add(r: &mut Poly, a: &Poly) {
    for i in 0..256 {
        r[i] = addq(r[i], a[i])
    }
}
fn sub(r: &mut Poly, a: &Poly) {
    for i in 0..256 {
        r[i] = subq(r[i], a[i])
    }
}
fn over(p: &Poly, b: i32) -> bool {
    let mut x = 0;
    for &c in p {
        x |= (b - 1 - absq(c)) >> 31
    }
    x != 0
}
fn pack(o: &mut [u8], p: &Poly, bits: usize, top: i32) {
    o.fill(0);
    for i in 0..256 {
        let v = if top != 0 { top - cen(p[i]) } else { p[i] } as u32;
        for b in 0..bits {
            o[(i * bits + b) / 8] |= ((v >> b & 1) as u8) << ((i * bits + b) % 8)
        }
    }
}
fn unpack(o: &[u8], bits: usize, top: i32) -> Poly {
    let mut p = ZERO;
    for i in 0..256 {
        let mut v = 0;
        for b in 0..bits {
            v |= ((o[(i * bits + b) / 8] >> ((i * bits + b) % 8) & 1) as i32) << b
        }
        p[i] = if top != 0 { pos(top - v) } else { v }
    }
    p
}
fn row(rho: &[u8], r: usize, s: usize) -> Poly {
    let mut h = Sponge::new(168, 0x1f);
    h.put(rho).put(&[s as u8, r as u8]).end();
    let mut a = ZERO;
    let mut j = 0;
    let mut b = [0; 168];
    while j < 256 {
        h.get(&mut b);
        for c in b.chunks(3) {
            let v = c[0] as i32 | (c[1] as i32) << 8 | (c[2] as i32 & 0x7f) << 16;
            if v < Q && j < 256 {
                a[j] = v;
                j += 1
            }
        }
    }
    a
}
fn small(rp: &[u8], n: usize) -> Poly {
    let mut h = Sponge::new(136, 0x1f);
    h.put(rp).put(&[n as u8, (n >> 8) as u8]).end();
    let mut a = ZERO;
    let mut j = 0;
    let mut b = [0; 136];
    while j < 256 {
        h.get(&mut b);
        for c in b {
            for v in [c & 15, c >> 4] {
                if v < 15 && j < 256 {
                    a[j] = pos(2 - (v as i32 - (v as i32 * 205 >> 10) * 5));
                    j += 1
                }
            }
        }
    }
    crate::wipe(&mut b);
    a
}
fn ball(ch: &[u8]) -> Poly {
    let mut h = Sponge::new(136, 0x1f);
    h.put(ch).end();
    let mut s = [0; 8];
    h.get(&mut s);
    let s = u64::from_le_bytes(s);
    let mut c = ZERO;
    for i in 256 - TAU..256 {
        let mut b = [0];
        loop {
            h.get(&mut b);
            if b[0] as usize <= i {
                break;
            }
        }
        let j = b[0] as usize;
        c[i] = c[j];
        c[j] = if s >> (i + TAU - 256) & 1 == 1 {
            Q - 1
        } else {
            1
        }
    }
    c
}
fn split(r: i32) -> (i32, i32) {
    let q = (r as u64 * ((1u64 << 42) / (2 * G2) as u64 + 1) >> 42) as i32;
    let a = r - q * 2 * G2;
    let u = (G2 - a) >> 31;
    let (q, a) = (q - u, a - (u & (2 * G2)));
    let e = (15 - q) >> 31;
    (q & !e, a + e)
}
pub fn keygen(seed: &[u8; 32]) -> ([u8; PK], [u8; SK]) {
    let mut g: [u8; 128] = shake256(&[seed, &[K as u8, L as u8]]);
    let mut pk = [0; PK];
    let mut sk = [0; SK];
    pk[..32].copy_from_slice(&g[..32]);
    sk[..32].copy_from_slice(&g[..32]);
    sk[32..64].copy_from_slice(&g[96..]);
    let mut s1 = [ZERO; L];
    for i in 0..L {
        s1[i] = small(&g[32..96], i);
        pack(&mut sk[128 + 96 * i..224 + 96 * i], &s1[i], 3, 2);
        ntt(&mut s1[i])
    }
    for i in 0..K {
        let mut s2 = small(&g[32..96], L + i);
        let o = 128 + 96 * (L + i);
        pack(&mut sk[o..o + 96], &s2, 3, 2);
        let mut t = ZERO;
        for j in 0..L {
            mac(&mut t, &row(&g[..32], i, j), &s1[j])
        }
        intt(&mut t);
        add(&mut t, &s2);
        crate::wipe(&mut s2);
        let (mut hi, mut lo) = (ZERO, ZERO);
        for j in 0..256 {
            let mut l = t[j] & ((1 << D) - 1);
            l -= ((1 << (D - 1)) - l) >> 31 & (1 << D);
            lo[j] = pos(l);
            hi[j] = (t[j] - l) >> D
        }
        pack(&mut pk[32 + 320 * i..352 + 320 * i], &hi, 10, 0);
        let o = 128 + 96 * (L + K) + 416 * i;
        pack(&mut sk[o..o + 416], &lo, D, 1 << (D - 1))
    }
    let tr: [u8; 64] = shake256(&[&pk]);
    sk[64..128].copy_from_slice(&tr);
    for p in &mut s1 {
        crate::wipe(p)
    }
    crate::wipe(&mut g);
    (pk, sk)
}
pub fn sign(sk: &[u8; SK], rnd: &[u8; 32], m: &[u8]) -> [u8; SIG] {
    let at = |o: usize, n: usize| &sk[o..o + n];
    let mut s1: Vec<Poly> = (0..L)
        .map(|i| {
            let mut p = unpack(at(128 + 96 * i, 96), 3, 2);
            ntt(&mut p);
            p
        })
        .collect();
    let mut s2: Vec<Poly> = (0..K)
        .map(|i| {
            let mut p = unpack(at(128 + 96 * (L + i), 96), 3, 2);
            ntt(&mut p);
            p
        })
        .collect();
    let mut t0: Vec<Poly> = (0..K)
        .map(|i| {
            let mut p = unpack(at(128 + 96 * (L + K) + 416 * i, 416), D, 1 << (D - 1));
            ntt(&mut p);
            p
        })
        .collect();
    let a: Vec<Vec<Poly>> = (0..K)
        .map(|i| (0..L).map(|j| row(&sk[..32], i, j)).collect())
        .collect();
    let mu: [u8; 64] = shake256(&[&sk[64..128], &[0, 0], m]);
    let mut rp: [u8; 64] = shake256(&[&sk[32..64], rnd, &mu]);
    let mut sig = [0; SIG];
    let mut kap = 0usize;
    loop {
        let mut y: Vec<Poly> = (0..L)
            .map(|i| {
                let k = kap + i;
                let mut b: [u8; 640] = shake256(&[&rp, &[k as u8, (k >> 8) as u8]]);
                let p = unpack(&b, 20, G1);
                crate::wipe(&mut b);
                p
            })
            .collect();
        kap += L;
        let yn: Vec<Poly> = y
            .iter()
            .map(|p| {
                let mut p = *p;
                ntt(&mut p);
                p
            })
            .collect();
        let mut w: Vec<Poly> = a
            .iter()
            .map(|r| {
                let mut w = ZERO;
                for j in 0..L {
                    mac(&mut w, &r[j], &yn[j])
                }
                intt(&mut w);
                w
            })
            .collect();
        let mut e = [0; 128 * K];
        for i in 0..K {
            pack(
                &mut e[128 * i..128 * i + 128],
                &w[i].map(|x| split(x).0),
                4,
                0,
            )
        }
        let ch: [u8; CH] = shake256(&[&mu, &e]);
        let mut c = ball(&ch);
        ntt(&mut c);
        let mut bad = false;
        for i in 0..L {
            add(&mut y[i], &mul(&c, &s1[i]));
            bad |= over(&y[i], G1 - BETA)
        }
        if !bad {
            for i in 0..K {
                sub(&mut w[i], &mul(&c, &s2[i]));
                bad |= over(&w[i].map(|x| pos(split(x).1)), G2 - BETA)
            }
        }
        if bad {
            continue;
        }
        let mut h = [0u8; OMEGA + K];
        let mut n = 0;
        for i in 0..K {
            let t = mul(&c, &t0[i]);
            if over(&t, G2) {
                bad = true;
                break;
            }
            for j in 0..256 {
                if split(w[i][j]).0 != split(addq(w[i][j], t[j])).0 {
                    if n == OMEGA {
                        bad = true;
                        break;
                    }
                    h[n] = j as u8;
                    n += 1
                }
            }
            h[OMEGA + i] = n as u8
        }
        if bad {
            continue;
        }
        sig[..CH].copy_from_slice(&ch);
        for i in 0..L {
            pack(&mut sig[CH + 640 * i..CH + 640 * (i + 1)], &y[i], 20, G1)
        }
        sig[CH + 640 * L..].copy_from_slice(&h);
        break;
    }
    for p in s1.iter_mut().chain(&mut s2).chain(&mut t0) {
        crate::wipe(p)
    }
    crate::wipe(&mut rp);
    sig
}
#[must_use]
pub fn verify(pk: &[u8; PK], m: &[u8], sig: &[u8; SIG]) -> bool {
    let h = &sig[CH + 640 * L..];
    let mut z = [ZERO; L];
    for i in 0..L {
        z[i] = unpack(&sig[CH + 640 * i..CH + 640 * (i + 1)], 20, G1);
        if over(&z[i], G1 - BETA) {
            return false;
        }
        ntt(&mut z[i])
    }
    let mut hint = [[false; 256]; K];
    let mut at = 0;
    for i in 0..K {
        let e = h[OMEGA + i] as usize;
        if e < at || e > OMEGA {
            return false;
        }
        for j in at..e {
            if j > at && h[j] <= h[j - 1] {
                return false;
            }
            hint[i][h[j] as usize] = true
        }
        at = e
    }
    if h[at..OMEGA].iter().any(|&x| x != 0) {
        return false;
    }
    let tr: [u8; 64] = shake256(&[pk]);
    let mu: [u8; 64] = shake256(&[&tr, &[0, 0], m]);
    let mut c = ball(&sig[..CH]);
    ntt(&mut c);
    let mut e = [0; 128 * K];
    for i in 0..K {
        let mut w = ZERO;
        for j in 0..L {
            mac(&mut w, &row(&pk[..32], i, j), &z[j])
        }
        let mut t = unpack(&pk[32 + 320 * i..352 + 320 * i], 10, 0);
        for x in &mut t {
            *x = mulq(*x, 1 << D)
        }
        ntt(&mut t);
        for j in 0..256 {
            w[j] = subq(w[j], mulq(c[j], t[j]))
        }
        intt(&mut w);
        for j in 0..256 {
            let (mut a, l) = split(w[j]);
            if hint[i][j] {
                a = (a + if l > 0 { 1 } else { 15 }) & 15
            }
            w[j] = a
        }
        pack(&mut e[128 * i..128 * i + 128], &w, 4, 0)
    }
    crate::same(&shake256::<CH>(&[&mu, &e]), &sig[..CH])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_division() {
        for r in 0..Q {
            let mut a = r % (2 * G2);
            if a > G2 {
                a -= 2 * G2
            }
            let w = if r - a == Q - 1 {
                (0, a - 1)
            } else {
                ((r - a) / (2 * G2), a)
            };
            assert_eq!(split(r), w);
            let b = (r as i64 * 7919 % Q as i64) as i32;
            assert_eq!(mulq(r, b), (r as i64 * b as i64 % Q as i64) as i32);
            assert_eq!(
                mulq(Q - 1, r),
                ((Q as i64 - 1) * r as i64 % Q as i64) as i32
            )
        }
    }
}
