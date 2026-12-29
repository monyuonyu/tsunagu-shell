//! ECDSA P-256 の署名だけ。秘密の値で枝分かれも表引きもしない
use crate::sha2::H;
use tsunagu_core::{hash::hkdf512, proto::Rng, wipe};
type U = [u64; 4];
struct M {
    m: U,
    inv: u64,
    r2: U,
} // モンゴメリ
const fn adc(a: u64, b: u64, c: u64) -> (u64, u64) {
    let t = a as u128 + b as u128 + c as u128;
    (t as u64, (t >> 64) as u64)
}
const fn sbb(a: u64, b: u64, c: u64) -> (u64, u64) {
    let t = (a as u128).wrapping_sub(b as u128 + c as u128);
    (t as u64, (t >> 64) as u64 & 1)
}
/// c:a が m 以上なら m を引く
const fn red(a: U, c: u64, m: &U) -> U {
    let mut r = [0; 4];
    let mut b = 0;
    let mut i = 0;
    while i < 4 {
        let (x, y) = sbb(a[i], m[i], b);
        r[i] = x;
        b = y;
        i += 1
    }
    let k = core::hint::black_box(0u64.wrapping_sub(b & (c ^ 1)));
    let mut i = 0;
    while i < 4 {
        r[i] = a[i] & k | r[i] & !k;
        i += 1
    }
    r
}
const fn addm(a: &U, b: &U, m: &U) -> U {
    let mut r = [0; 4];
    let mut c = 0;
    let mut i = 0;
    while i < 4 {
        let (x, y) = adc(a[i], b[i], c);
        r[i] = x;
        c = y;
        i += 1
    }
    red(r, c, m)
}
impl M {
    const fn new(m: U) -> M {
        let mut v = 1u64;
        let mut i = 0;
        while i < 6 {
            v = v.wrapping_mul(2u64.wrapping_sub(m[0].wrapping_mul(v)));
            i += 1
        }
        let mut r = [1, 0, 0, 0];
        let mut i = 0;
        while i < 512 {
            r = addm(&r, &r, &m);
            i += 1
        }
        M {
            m,
            inv: 0u64.wrapping_sub(v),
            r2: r,
        }
    }
    fn mul(&self, a: &U, b: &U) -> U {
        let mut t = [0u64; 6];
        for i in 0..4 {
            let mut c = 0u128;
            for j in 0..4 {
                let v = t[j] as u128 + a[j] as u128 * b[i] as u128 + c;
                t[j] = v as u64;
                c = v >> 64
            }
            let v = t[4] as u128 + c;
            t[4] = v as u64;
            t[5] = (v >> 64) as u64;
            let k = t[0].wrapping_mul(self.inv);
            let mut c = (t[0] as u128 + k as u128 * self.m[0] as u128) >> 64;
            for j in 1..4 {
                let v = t[j] as u128 + k as u128 * self.m[j] as u128 + c;
                t[j - 1] = v as u64;
                c = v >> 64
            }
            let v = t[4] as u128 + c;
            t[3] = v as u64;
            t[4] = t[5] + (v >> 64) as u64
        }
        red([t[0], t[1], t[2], t[3]], t[4], &self.m)
    }
    fn add(&self, a: &U, b: &U) -> U {
        addm(a, b, &self.m)
    }
    fn sub(&self, a: &U, b: &U) -> U {
        let mut r = [0; 4];
        let mut c = 0;
        for i in 0..4 {
            (r[i], c) = sbb(a[i], b[i], c)
        }
        let k = core::hint::black_box(0u64.wrapping_sub(c));
        let mut c = 0;
        for i in 0..4 {
            (r[i], c) = adc(r[i], self.m[i] & k, c)
        }
        r
    }
    fn to(&self, a: &U) -> U {
        self.mul(a, &self.r2)
    }
    fn from(&self, a: &U) -> U {
        self.mul(a, &[1, 0, 0, 0])
    }
    /// a^(m-2)。指数は公開の値なので、枝分かれしてよい
    fn inv(&self, a: &U) -> U {
        let e = [self.m[0] - 2, self.m[1], self.m[2], self.m[3]];
        let mut r = self.to(&[1, 0, 0, 0]);
        for i in (0..256).rev() {
            r = self.mul(&r, &r);
            if e[i / 64] >> (i % 64) & 1 == 1 {
                r = self.mul(&r, a)
            }
        }
        r
    }
}
const P: M = M::new([0xffffffffffffffff, 0xffffffff, 0, 0xffffffff00000001]);
const N: M = M::new([
    0xf3b9cac2fc632551,
    0xbce6faada7179e84,
    0xffffffffffffffff,
    0xffffffff00000000,
]);
const B: U = [
    0x3bce3c3e27d2604b,
    0x651d06b0cc53b0f6,
    0xb3ebbd55769886bc,
    0x5ac635d8aa3a93e7,
];
const GX: U = [
    0xf4a13945d898c296,
    0x77037d812deb33a0,
    0xf8bce6e563a440f2,
    0x6b17d1f2e12c4247,
];
const GY: U = [
    0xcbb6406837bf51f5,
    0x2bce33576b315ece,
    0x8ee7eb4a7c0f9e16,
    0x4fe342e2fe1a7f9b,
];
type Pt = [U; 3];
/// どんな 2 点でも同じ手順で足せる式（Renes–Costello–Batina 2015、a = -3）
fn padd(p: &Pt, q: &Pt, b: &U) -> Pt {
    let (m, a, s) = (
        |x: &U, y: &U| P.mul(x, y),
        |x: &U, y: &U| P.add(x, y),
        |x: &U, y: &U| P.sub(x, y),
    );
    let [x1, y1, z1] = p;
    let [x2, y2, z2] = q;
    let (t0, t1, t2) = (m(x1, x2), m(y1, y2), m(z1, z2));
    let t3 = s(&m(&a(x1, y1), &a(x2, y2)), &a(&t0, &t1));
    let t4 = s(&m(&a(y1, z1), &a(y2, z2)), &a(&t1, &t2));
    let y3 = s(&m(&a(x1, z1), &a(x2, z2)), &a(&t0, &t2));
    let x = s(&y3, &m(b, &t2));
    let x = a(&x, &a(&x, &x));
    let (z3, x3) = (s(&t1, &x), a(&t1, &x));
    let t2 = a(&t2, &a(&t2, &t2));
    let y = s(&s(&m(b, &y3), &t2), &t0);
    let y = a(&y, &a(&y, &y));
    let t0 = s(&a(&t0, &a(&t0, &t0)), &t2);
    [
        s(&m(&t3, &x3), &m(&t4, &y)),
        a(&m(&x3, &z3), &m(&t0, &y)),
        a(&m(&t4, &z3), &m(&t3, &t0)),
    ]
}
/// k × 基点。毎回同じ数だけ足す
fn base(k: &U) -> (U, U) {
    let one = P.to(&[1, 0, 0, 0]);
    let b = P.to(&B);
    let g = [P.to(&GX), P.to(&GY), one];
    let mut r: Pt = [[0; 4], one, [0; 4]];
    for i in (0..256).rev() {
        r = padd(&r, &r, &b);
        let t = padd(&r, &g, &b);
        let k = 0u64.wrapping_sub(core::hint::black_box(k[i / 64] >> (i % 64) & 1));
        for c in 0..3 {
            for l in 0..4 {
                r[c][l] = t[c][l] & k | r[c][l] & !k
            }
        }
    }
    let z = P.inv(&r[2]);
    (P.from(&P.mul(&r[0], &z)), P.from(&P.mul(&r[1], &z)))
}
/// k × 点（公開の値だけに使う。署名を確かめるとき）
fn times(k: &U, q: &Pt, b: &U) -> Pt {
    let mut r: Pt = [[0; 4], P.to(&[1, 0, 0, 0]), [0; 4]];
    for i in (0..256).rev() {
        r = padd(&r, &r, b);
        if k[i / 64] >> (i % 64) & 1 == 1 {
            r = padd(&r, q, b)
        }
    }
    r
}
fn less(a: &U, m: &U) -> bool {
    a.iter().rev().cmp(m.iter().rev()).is_lt()
}
/// DER の署名から r と s。書き方がただ 1 通りのものだけを受ける
fn unpack(d: &[u8]) -> Option<(U, U)> {
    if d.len() < 8 || d[0] != 0x30 || d[1] as usize != d.len() - 2 {
        return None;
    }
    let mut i = 2;
    let mut one = || -> Option<U> {
        if *d.get(i)? != 2 {
            return None;
        }
        let n = *d.get(i + 1)? as usize;
        let b = d.get(i + 2..i + 2 + n)?;
        i += 2 + n;
        if n == 0 || n > 33 || b[0] > 127 || n > 1 && b[0] == 0 && b[1] < 128 {
            return None;
        }
        let b = if b[0] == 0 && n > 1 { &b[1..] } else { b };
        if b.len() > 32 {
            return None;
        }
        let mut o = [0; 32];
        o[32 - b.len()..].copy_from_slice(b);
        Some(be(&o))
    };
    let r = (one()?, one()?);
    (i == d.len()).then_some(r)
}
/// 署名を確かめる。key は点の x と y、h は文の SHA-256、sig は DER
pub fn verify(key: &[u8; 64], h: &H, sig: &[u8]) -> bool {
    let (x, y) = (be(&key[..32]), be(&key[32..]));
    let Some((r, s)) = unpack(sig) else {
        return false;
    };
    if !less(&x, &P.m)
        || !less(&y, &P.m)
        || !less(&r, &N.m)
        || !less(&s, &N.m)
        || r == [0; 4]
        || s == [0; 4]
    {
        return false;
    }
    let (b, one) = (P.to(&B), P.to(&[1, 0, 0, 0]));
    let q = [P.to(&x), P.to(&y), one];
    let x3 = P.mul(&P.mul(&q[0], &q[0]), &q[0]);
    if P.mul(&q[1], &q[1]) != P.add(&P.sub(&x3, &P.add(&q[0], &P.add(&q[0], &q[0]))), &b) {
        return false;
    } // 曲線の上の点か
    let w = N.inv(&N.to(&s));
    let (u, v) = (
        N.from(&N.mul(&N.to(&red(be(h), 0, &N.m)), &w)),
        N.from(&N.mul(&N.to(&r), &w)),
    );
    let g = [P.to(&GX), P.to(&GY), one];
    let t = padd(&times(&u, &g, &b), &times(&v, &q, &b), &b);
    if t[2] == [0; 4] {
        return false;
    }
    red(P.from(&P.mul(&t[0], &P.inv(&t[2]))), 0, &N.m) == r
}
fn be(b: &[u8]) -> U {
    core::array::from_fn(|i| u64::from_be_bytes(b[24 - 8 * i..32 - 8 * i].try_into().unwrap()))
}
fn out(a: &U) -> [u8; 32] {
    let mut o = [0; 32];
    for i in 0..4 {
        o[24 - 8 * i..32 - 8 * i].copy_from_slice(&a[i].to_be_bytes())
    }
    o
}
pub struct Key {
    d: U,
    pub public: [u8; 65],
}
impl Drop for Key {
    fn drop(&mut self) {
        wipe(&mut self.d)
    }
}
impl Key {
    pub fn new(d: &[u8; 32]) -> Option<Key> {
        let d = be(d);
        if d == [0; 4] || red(d, 0, &N.m) != d {
            return None;
        }
        let (x, y) = base(&d);
        let mut p = [4; 65];
        p[1..33].copy_from_slice(&out(&x));
        p[33..].copy_from_slice(&out(&y));
        Some(Key { d, public: p })
    }
    /// 署名（DER の形）。1 回きりの数は、鍵・文・新しい乱数を混ぜて作る（乱数が弱くても鍵が漏れない）
    pub fn sign(&self, h: &H, rng: &mut impl Rng) -> Option<Vec<u8>> {
        let z = red(be(h), 0, &N.m);
        let mut e: [u8; 32] = rng.get()?;
        let mut db = out(&self.d);
        let d = N.to(&self.d);
        let mut n = 0u8;
        loop {
            let mut w: [u8; 64] = hkdf512(h, &[&db, &e, &[n]], b"tsunagu p256 nonce");
            n = n.checked_add(1)?;
            let mut k = N.add(&N.mul(&be(&w[..32]), &N.r2), &red(be(&w[32..]), 0, &N.m));
            wipe(&mut w);
            let r = red(base(&k).0, 0, &N.m);
            let s = N.from(&N.mul(&N.inv(&N.to(&k)), &N.add(&N.to(&z), &N.mul(&N.to(&r), &d))));
            wipe(&mut k);
            if r == [0; 4] || s == [0; 4] {
                continue;
            }
            wipe(&mut e);
            wipe(&mut db);
            let mut o = vec![0x30, 0];
            for v in [r, s] {
                let b = out(&v);
                let i = b.iter().position(|x| *x != 0).unwrap();
                let p = b[i] >> 7;
                o.extend_from_slice(&[2, 32 - i as u8 + p]);
                if p == 1 {
                    o.push(0)
                }
                o.extend_from_slice(&b[i..])
            }
            o[1] = o.len() as u8 - 2;
            return Some(o);
        }
    }
}
