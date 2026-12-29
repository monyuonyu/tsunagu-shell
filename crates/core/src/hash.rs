//! SHA-3・SHAKE（FIPS 202）、SHA-512（FIPS 180-4）、HMAC・HKDF-SHA-512（RFC 2104・5869）
fn f1600(s: &mut [u64; 25]) {
    const RC: [u64; 24] = [
        1,
        0x8082,
        0x800000000000808a,
        0x8000000080008000,
        0x808b,
        0x80000001,
        0x8000000080008081,
        0x8000000000008009,
        0x8a,
        0x88,
        0x80008009,
        0x8000000a,
        0x8000808b,
        0x800000000000008b,
        0x8000000000008089,
        0x8000000000008003,
        0x8000000000008002,
        0x8000000000000080,
        0x800a,
        0x800000008000000a,
        0x8000000080008081,
        0x8000000000008080,
        0x80000001,
        0x8000000080008008,
    ];
    const R: [u32; 24] = [
        1, 3, 6, 10, 15, 21, 28, 36, 45, 55, 2, 14, 27, 41, 56, 8, 25, 43, 62, 18, 39, 61, 20, 44,
    ];
    const L: [usize; 24] = [
        10, 7, 11, 17, 18, 3, 5, 16, 8, 21, 24, 4, 15, 23, 19, 13, 12, 2, 20, 14, 22, 9, 6, 1,
    ];
    for rc in RC {
        let mut b = [0u64; 5];
        for i in 0..5 {
            b[i] = s[i] ^ s[i + 5] ^ s[i + 10] ^ s[i + 15] ^ s[i + 20]
        }
        for i in 0..5 {
            let t = b[(i + 4) % 5] ^ b[(i + 1) % 5].rotate_left(1);
            for j in (0..25).step_by(5) {
                s[i + j] ^= t
            }
        }
        let mut t = s[1];
        for i in 0..24 {
            let x = s[L[i]];
            s[L[i]] = t.rotate_left(R[i]);
            t = x
        }
        for j in (0..25).step_by(5) {
            b.copy_from_slice(&s[j..j + 5]);
            for i in 0..5 {
                s[j + i] = b[i] ^ (!b[(i + 1) % 5] & b[(i + 2) % 5])
            }
        }
        s[0] ^= rc;
    }
}
pub struct Sponge {
    s: [u64; 25],
    rate: usize,
    p: usize,
    pad: u8,
}
impl Sponge {
    pub fn new(rate: usize, pad: u8) -> Self {
        Sponge {
            s: [0; 25],
            rate,
            p: 0,
            pad,
        }
    }
    pub fn put(&mut self, d: &[u8]) -> &mut Self {
        for &x in d {
            self.s[self.p / 8] ^= (x as u64) << (8 * (self.p % 8));
            self.p += 1;
            if self.p == self.rate {
                f1600(&mut self.s);
                self.p = 0
            }
        }
        self
    }
    pub fn end(&mut self) -> &mut Self {
        self.s[self.p / 8] ^= (self.pad as u64) << (8 * (self.p % 8));
        self.s[self.rate / 8 - 1] ^= 1 << 63;
        f1600(&mut self.s);
        self.p = 0;
        self
    }
    pub fn get(&mut self, o: &mut [u8]) {
        for x in o {
            if self.p == self.rate {
                f1600(&mut self.s);
                self.p = 0
            }
            *x = (self.s[self.p / 8] >> (8 * (self.p % 8))) as u8;
            self.p += 1
        }
    }
}
impl Drop for Sponge {
    fn drop(&mut self) {
        crate::wipe(&mut self.s)
    }
}
fn x<const N: usize>(rate: usize, pad: u8, d: &[&[u8]]) -> [u8; N] {
    let mut s = Sponge::new(rate, pad);
    for p in d {
        s.put(p);
    }
    let mut o = [0; N];
    s.end().get(&mut o);
    o
}
pub fn sha3_256(d: &[&[u8]]) -> [u8; 32] {
    x(136, 6, d)
}
pub fn sha3_512(d: &[&[u8]]) -> [u8; 64] {
    x(72, 6, d)
}
pub fn shake256<const N: usize>(d: &[&[u8]]) -> [u8; N] {
    x(136, 0x1f, d)
}

pub const K: [u64; 80] = k512();
const fn k512() -> [u64; 80] {
    // 素数の立方根の小数部。表を写し間違えないよう、計算して作る
    let mut k = [0u64; 80];
    let mut n = 2u64;
    let mut i = 0;
    while i < 80 {
        let mut p = true;
        let mut d = 2;
        while d * d <= n {
            if n % d == 0 {
                p = false
            }
            d += 1
        }
        if p {
            k[i] = root(n, 3);
            i += 1
        }
        n += 1
    }
    k
}
const fn root(n: u64, e: u32) -> u64 {
    // floor(n^(1/e) * 2^64) の下 64 ビット
    let mut r: u128 = 0;
    let mut b = 68;
    while b > 0 {
        b -= 1;
        let t = r | 1 << b;
        if le(t, n, e) {
            r = t
        }
    }
    r as u64
}
const fn le(t: u128, n: u64, e: u32) -> bool {
    // t^e <= n * 2^(64e)
    let a = [t as u64, (t >> 64) as u64, 0, 0];
    let mut m = a;
    let mut i = 1;
    while i < e {
        m = mul(m, a);
        i += 1
    }
    let mut c = [0u64; 4];
    c[e as usize] = n;
    let mut j = 4;
    while j > 0 {
        j -= 1;
        if m[j] != c[j] {
            return m[j] < c[j];
        }
    }
    true
}
const fn mul(a: [u64; 4], b: [u64; 4]) -> [u64; 4] {
    let mut r = [0u64; 4];
    let mut i = 0;
    while i < 4 {
        let mut c = 0u128;
        let mut j = 0;
        while i + j < 4 {
            let t = a[i] as u128 * b[j] as u128 + r[i + j] as u128 + c;
            r[i + j] = t as u64;
            c = t >> 64;
            j += 1
        }
        i += 1
    }
    r
}
pub const IV: [u64; 8] = [
    root(2, 2),
    root(3, 2),
    root(5, 2),
    root(7, 2),
    root(11, 2),
    root(13, 2),
    root(17, 2),
    root(19, 2),
];
fn block(h: &mut [u64; 8], b: &[u8]) {
    let mut w = [0u64; 80];
    for i in 0..16 {
        w[i] = u64::from_be_bytes(b[8 * i..8 * i + 8].try_into().unwrap())
    }
    for i in 16..80 {
        let (a, b) = (w[i - 15], w[i - 2]);
        w[i] = w[i - 16]
            .wrapping_add(a.rotate_right(1) ^ a.rotate_right(8) ^ a >> 7)
            .wrapping_add(w[i - 7])
            .wrapping_add(b.rotate_right(19) ^ b.rotate_right(61) ^ b >> 6)
    }
    let mut v = *h;
    for i in 0..80 {
        let t = v[7]
            .wrapping_add(v[4].rotate_right(14) ^ v[4].rotate_right(18) ^ v[4].rotate_right(41))
            .wrapping_add((v[4] & v[5]) ^ (!v[4] & v[6]))
            .wrapping_add(K[i])
            .wrapping_add(w[i]);
        let u = (v[0].rotate_right(28) ^ v[0].rotate_right(34) ^ v[0].rotate_right(39))
            .wrapping_add((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]));
        v = [
            t.wrapping_add(u),
            v[0],
            v[1],
            v[2],
            v[3].wrapping_add(t),
            v[4],
            v[5],
            v[6],
        ];
    }
    for i in 0..8 {
        h[i] = h[i].wrapping_add(v[i])
    }
    crate::wipe(&mut w);
}
pub fn sha512(d: &[&[u8]]) -> [u8; 64] {
    let mut h = IV;
    let mut b = [0u8; 128];
    let (mut p, mut n) = (0, 0u128);
    for s in d {
        for &x in *s {
            b[p] = x;
            p += 1;
            n += 8;
            if p == 128 {
                block(&mut h, &b);
                p = 0
            }
        }
    }
    b[p] = 0x80;
    b[p + 1..].fill(0);
    if p >= 112 {
        block(&mut h, &b);
        b.fill(0)
    }
    b[112..].copy_from_slice(&n.to_be_bytes());
    block(&mut h, &b);
    crate::wipe(&mut b);
    let mut o = [0; 64];
    for i in 0..8 {
        o[8 * i..8 * i + 8].copy_from_slice(&h[i].to_be_bytes())
    }
    o
}
pub fn hmac512(key: &[u8], d: &[&[u8]]) -> [u8; 64] {
    let mut k = [0u8; 128];
    if key.len() > 128 {
        k[..64].copy_from_slice(&sha512(&[key]))
    } else {
        k[..key.len()].copy_from_slice(key)
    }
    let mut i = k.map(|x| x ^ 0x36);
    let mut o = k.map(|x| x ^ 0x5c);
    let mut v: Vec<&[u8]> = vec![&i];
    v.extend_from_slice(d);
    let r = sha512(&[&o, &sha512(&v)]);
    crate::wipe(&mut k);
    crate::wipe(&mut i);
    crate::wipe(&mut o);
    r
}
pub fn hkdf512<const N: usize>(salt: &[u8], ikm: &[&[u8]], info: &[u8]) -> [u8; N] {
    let mut prk = hmac512(salt, ikm);
    let mut o = [0; N];
    let mut t = [0u8; 64];
    for (i, c) in o.chunks_mut(64).enumerate() {
        t = if i == 0 {
            hmac512(&prk, &[info, &[1]])
        } else {
            hmac512(&prk, &[&t, info, &[i as u8 + 1]])
        };
        c.copy_from_slice(&t[..c.len()])
    }
    crate::wipe(&mut prk);
    crate::wipe(&mut t);
    o
}
