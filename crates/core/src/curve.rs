//! X25519（RFC 7748）と Ed25519（RFC 8032）。重ねる側の暗号
use crate::hash::sha512;
#[derive(Clone, Copy)]
struct F([u64; 5]);
const M: u64 = (1 << 51) - 1;
impl F {
    const O: F = F([0; 5]);
    const I: F = F([1, 0, 0, 0, 0]);
    fn de(b: &[u8; 32]) -> F {
        let v = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        F([
            v(0) & M,
            v(6) >> 3 & M,
            v(12) >> 6 & M,
            v(19) >> 1 & M,
            v(24) >> 12 & M,
        ])
    }
    fn carry(mut self) -> F {
        let a = &mut self.0;
        let mut c = 0;
        for x in a.iter_mut() {
            *x += c;
            c = *x >> 51;
            *x &= M
        }
        a[0] += c * 19;
        self
    }
    fn en(self) -> [u8; 32] {
        let mut a = self.carry().carry().0;
        let mut q = (a[0] + 19) >> 51;
        for i in 1..5 {
            q = (a[i] + q) >> 51
        }
        a[0] += 19 * q;
        let mut c = 0;
        for x in a.iter_mut() {
            *x += c;
            c = *x >> 51;
            *x &= M
        }
        let w = [
            a[0] | a[1] << 51,
            a[1] >> 13 | a[2] << 38,
            a[2] >> 26 | a[3] << 25,
            a[3] >> 39 | a[4] << 12,
        ];
        let mut o = [0; 32];
        for i in 0..4 {
            o[8 * i..8 * i + 8].copy_from_slice(&w[i].to_le_bytes())
        }
        o
    }
    fn add(self, b: F) -> F {
        let mut r = self;
        for i in 0..5 {
            r.0[i] += b.0[i]
        }
        r.carry()
    }
    fn sub(self, b: F) -> F {
        const T: [u64; 5] = [(M - 18) * 4, M * 4, M * 4, M * 4, M * 4];
        let mut r = self;
        for i in 0..5 {
            r.0[i] = r.0[i] + T[i] - b.0[i]
        }
        r.carry()
    }
    fn mul(self, b: F) -> F {
        let mut t = [0u128; 5];
        for i in 0..5 {
            for j in 0..5 {
                t[(i + j) % 5] +=
                    self.0[i] as u128 * (b.0[j] * if i + j > 4 { 19 } else { 1 }) as u128
            }
        }
        let mut r = [0u64; 5];
        let mut c = 0u128;
        for i in 0..5 {
            let v = t[i] + c;
            r[i] = v as u64 & M;
            c = v >> 51
        }
        r[0] += (c * 19) as u64;
        F(r).carry()
    }
    fn sq(self) -> F {
        self.mul(self)
    }
    fn sqn(self, n: usize) -> F {
        let mut r = self;
        for _ in 0..n {
            r = r.sq()
        }
        r
    }
    fn p250(self) -> (F, F) {
        let a2 = self.sq();
        let a9 = a2.sqn(2).mul(self);
        let a11 = a9.mul(a2);
        let x5 = a11.sq().mul(a9);
        let x10 = x5.sqn(5).mul(x5);
        let x20 = x10.sqn(10).mul(x10);
        let x40 = x20.sqn(20).mul(x20);
        let x50 = x40.sqn(10).mul(x10);
        let x100 = x50.sqn(50).mul(x50);
        let x200 = x100.sqn(100).mul(x100);
        (x200.sqn(50).mul(x50), a11)
    }
    fn inv(self) -> F {
        let (a, b) = self.p250();
        a.sqn(5).mul(b)
    }
    fn p58(self) -> F {
        self.p250().0.sqn(2).mul(self)
    }
    fn pick(c: u64, a: F, b: F) -> F {
        let m = 0u64.wrapping_sub(core::hint::black_box(c));
        let mut r = b;
        for i in 0..5 {
            r.0[i] ^= m & (a.0[i] ^ b.0[i])
        }
        r
    } // c が 1 なら a
    fn eq(self, b: F) -> bool {
        crate::same(&self.en(), &b.en())
    }
    fn neg(self) -> F {
        F::O.sub(self)
    }
}
/// 0 になる弱い相手の鍵なら None
pub fn x25519(k: &[u8; 32], u: &[u8; 32]) -> Option<[u8; 32]> {
    let mut e = *k;
    e[0] &= 248;
    e[31] = e[31] & 127 | 64;
    let mut ub = *u;
    ub[31] &= 127;
    let x1 = F::de(&ub);
    let (mut x2, mut z2, mut x3, mut z3, mut sw) = (F::I, F::O, x1, F::I, 0u64);
    for t in (0..255).rev() {
        let b = (e[t / 8] >> (t % 8) & 1) as u64;
        sw ^= b;
        (x2, x3) = (F::pick(sw, x3, x2), F::pick(sw, x2, x3));
        (z2, z3) = (F::pick(sw, z3, z2), F::pick(sw, z2, z3));
        sw = b;
        let (a, bb) = (x2.add(z2), x2.sub(z2));
        let (aa, b2) = (a.sq(), bb.sq());
        let ee = aa.sub(b2);
        let da = x3.sub(z3).mul(a);
        let cb = x3.add(z3).mul(bb);
        x3 = da.add(cb).sq();
        z3 = x1.mul(da.sub(cb).sq());
        x2 = aa.mul(b2);
        z2 = ee.mul(aa.add(ee.mul(F([121665, 0, 0, 0, 0]))));
    }
    crate::wipe(&mut e);
    let r = F::pick(sw, x3, x2).mul(F::pick(sw, z3, z2).inv()).en();
    if crate::same(&r, &[0; 32]) {
        None
    } else {
        Some(r)
    }
}
pub fn x25519_base(k: &[u8; 32]) -> [u8; 32] {
    let mut n = [0; 32];
    n[0] = 9;
    x25519(k, &n).unwrap_or([0; 32])
}

#[derive(Clone, Copy)]
struct P {
    x: F,
    y: F,
    z: F,
    t: F,
}
struct C {
    d: F,
    d2: F,
    i: F,
    b: P,
}
fn consts() -> &'static C {
    static S: std::sync::OnceLock<C> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let n = |v| F([v, 0, 0, 0, 0]);
        let d = n(121665).neg().mul(n(121666).inv());
        let two = n(2);
        let i = two.p58().sq().mul(two); // sqrt(-1) = 2^((p-1)/4)
        let mut c = C {
            d,
            d2: d.add(d),
            i,
            b: P {
                x: F::O,
                y: F::I,
                z: F::I,
                t: F::O,
            },
        };
        let mut y = [0x66; 32];
        y[0] = 0x58;
        c.b = P::de_with(&y, &c).expect("基点");
        c
    })
}
impl P {
    const ID: P = P {
        x: F::O,
        y: F::I,
        z: F::I,
        t: F::O,
    };
    fn add(self, q: P, c: &C) -> P {
        let a = self.y.sub(self.x).mul(q.y.sub(q.x));
        let b = self.y.add(self.x).mul(q.y.add(q.x));
        let cc = self.t.mul(c.d2).mul(q.t);
        let zz = self.z.mul(q.z);
        let d = zz.add(zz);
        let (e, f, g, h) = (b.sub(a), d.sub(cc), d.add(cc), b.add(a));
        P {
            x: e.mul(f),
            y: g.mul(h),
            z: f.mul(g),
            t: e.mul(h),
        }
    }
    fn mul(self, k: &[u8; 32], c: &C) -> P {
        let mut r = P::ID;
        for t in (0..256).rev() {
            r = r.add(r, c);
            let s = r.add(self, c);
            let b = (k[t / 8] >> (t % 8) & 1) as u64;
            r = P {
                x: F::pick(b, s.x, r.x),
                y: F::pick(b, s.y, r.y),
                z: F::pick(b, s.z, r.z),
                t: F::pick(b, s.t, r.t),
            }
        }
        r
    }
    fn en(self) -> [u8; 32] {
        let i = self.z.inv();
        let mut o = self.y.mul(i).en();
        o[31] |= (self.x.mul(i).en()[0] & 1) << 7;
        o
    }
    fn de_with(b: &[u8; 32], c: &C) -> Option<P> {
        let mut yb = *b;
        let s = yb[31] >> 7;
        yb[31] &= 127;
        let y = F::de(&yb);
        if y.en() != yb {
            return None;
        }
        let y2 = y.sq();
        let (u, v) = (y2.sub(F::I), y2.mul(c.d).add(F::I));
        let v3 = v.sq().mul(v);
        let mut x = u.mul(v3).mul(u.mul(v3.sq()).mul(v).p58());
        let w = v.mul(x.sq());
        if !w.eq(u) {
            if !w.eq(u.neg()) {
                return None;
            }
            x = x.mul(c.i)
        }
        if x.eq(F::O) && s == 1 {
            return None;
        }
        if x.en()[0] & 1 != s {
            x = x.neg()
        }
        Some(P {
            x,
            y,
            z: F::I,
            t: x.mul(y),
        })
    }
}
const LL: [u64; 4] = [
    0x5812631a5cf5d3ed,
    0x14def9dea2f79cd6,
    0,
    0x1000000000000000,
];
fn modl(v: &[u64; 8]) -> [u8; 32] {
    let mut r = [0u64; 4];
    for t in (0..512).rev() {
        let mut c = v[t / 64] >> (t % 64) & 1;
        for x in r.iter_mut() {
            let n = *x >> 63;
            *x = *x << 1 | c;
            c = n
        }
        let mut s = [0u64; 4];
        let mut b = 0u64;
        for i in 0..4 {
            let d = r[i] as u128 + (1 << 64) - LL[i] as u128 - b as u128;
            s[i] = d as u64;
            b = 1 - (d >> 64) as u64
        }
        let m = core::hint::black_box(b.wrapping_sub(1));
        for i in 0..4 {
            r[i] = (s[i] & m) | (r[i] & !m)
        }
    }
    let mut o = [0; 32];
    for i in 0..4 {
        o[8 * i..8 * i + 8].copy_from_slice(&r[i].to_le_bytes())
    }
    o
}
fn w<const N: usize>(b: &[u8]) -> [u64; N] {
    let mut o = [0; N];
    for i in 0..N {
        o[i] = u64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap())
    }
    o
}
fn half(seed: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let mut h = sha512(&[seed]);
    let mut a: [u8; 32] = h[..32].try_into().unwrap();
    a[0] &= 248;
    a[31] = a[31] & 63 | 64;
    let p = h[32..].try_into().unwrap();
    crate::wipe(&mut h);
    (a, p)
}
pub fn ed_pub(seed: &[u8; 32]) -> [u8; 32] {
    let c = consts();
    let (mut a, _) = half(seed);
    let r = c.b.mul(&a, c).en();
    crate::wipe(&mut a);
    r
}
pub fn ed_sign(seed: &[u8; 32], pk: &[u8; 32], m: &[u8]) -> [u8; 64] {
    let c = consts();
    let (mut a, mut p) = half(seed);
    let mut r = modl(&w(&sha512(&[&p, m])));
    let rr = c.b.mul(&r, c).en();
    let k = modl(&w(&sha512(&[&rr, pk, m])));
    let (kw, aw, rw): ([u64; 4], [u64; 4], [u64; 4]) = (w(&k), w(&a), w(&r));
    let mut t = [0u64; 8];
    for i in 0..4 {
        let mut cy = 0u128;
        for j in 0..4 {
            let v = kw[i] as u128 * aw[j] as u128 + t[i + j] as u128 + cy;
            t[i + j] = v as u64;
            cy = v >> 64
        }
        t[i + 4] = cy as u64
    }
    let mut cy = 0u128;
    for i in 0..8 {
        let v = t[i] as u128 + if i < 4 { rw[i] } else { 0 } as u128 + cy;
        t[i] = v as u64;
        cy = v >> 64
    }
    let mut o = [0; 64];
    o[..32].copy_from_slice(&rr);
    o[32..].copy_from_slice(&modl(&t));
    crate::wipe(&mut a);
    crate::wipe(&mut p);
    crate::wipe(&mut r);
    crate::wipe(&mut t);
    o
}
#[must_use]
pub fn ed_verify(pk: &[u8; 32], m: &[u8], sig: &[u8; 64]) -> bool {
    let c = consts();
    let s: [u8; 32] = sig[32..].try_into().unwrap();
    let sw: [u64; 4] = w(&s);
    if !(0..4)
        .rev()
        .find(|&i| sw[i] != LL[i])
        .is_some_and(|i| sw[i] < LL[i])
    {
        return false;
    }
    let Some(a) = P::de_with(pk, c) else {
        return false;
    };
    let k = modl(&w(&sha512(&[&sig[..32], pk, m])));
    let n = P {
        x: a.x.neg(),
        t: a.t.neg(),
        ..a
    };
    crate::same(&c.b.mul(&s, c).add(n.mul(&k, c), c).en(), &sig[..32])
}
