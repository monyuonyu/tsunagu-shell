//! ChaCha20-Poly1305（RFC 8439）
fn qr(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7)
}
fn block(key: &[u8; 32], n: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let w = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
    let mut i = [0u32; 16];
    i[..4].copy_from_slice(&[0x61707865, 0x3320646e, 0x79622d32, 0x6b206574]);
    for k in 0..8 {
        i[4 + k] = w(&key[4 * k..4 * k + 4])
    }
    i[12] = n;
    for k in 0..3 {
        i[13 + k] = w(&nonce[4 * k..4 * k + 4])
    }
    let mut s = i;
    for _ in 0..10 {
        for k in 0..4 {
            qr(&mut s, k, k + 4, k + 8, k + 12)
        }
        for k in 0..4 {
            qr(
                &mut s,
                k,
                4 + (k + 1) % 4,
                8 + (k + 2) % 4,
                12 + (k + 3) % 4,
            )
        }
    }
    let mut o = [0; 64];
    for k in 0..16 {
        o[4 * k..4 * k + 4].copy_from_slice(&s[k].wrapping_add(i[k]).to_le_bytes())
    }
    o
}
fn stream(key: &[u8; 32], nonce: &[u8; 12], d: &mut [u8]) {
    for (i, c) in d.chunks_mut(64).enumerate() {
        let k = block(key, i as u32 + 1, nonce);
        for j in 0..c.len() {
            c[j] ^= k[j]
        }
    }
}
struct Poly {
    r: [u64; 5],
    h: [u64; 5],
    s: [u8; 16],
    b: [u8; 16],
    n: usize,
}
impl Poly {
    pub(crate) fn new(k: &[u8]) -> Self {
        let mut r = [0u8; 17];
        r[..16].copy_from_slice(&k[..16]);
        for i in [3, 7, 11, 15] {
            r[i] &= 15
        }
        for i in [4, 8, 12] {
            r[i] &= 252
        }
        Poly {
            r: limbs(&r),
            h: [0; 5],
            s: k[16..32].try_into().unwrap(),
            b: [0; 16],
            n: 0,
        }
    }
    fn step(&mut self, m: &[u8; 17]) {
        let m = limbs(m);
        for i in 0..5 {
            self.h[i] += m[i]
        }
        let mut d = [0u64; 5];
        for i in 0..5 {
            for j in 0..5 {
                d[(i + j) % 5] += self.h[i] * self.r[j] * if i + j > 4 { 5 } else { 1 }
            }
        }
        let mut c = 0;
        for i in 0..5 {
            d[i] += c;
            c = d[i] >> 26;
            d[i] &= 0x3ffffff
        }
        d[0] += c * 5;
        d[1] += d[0] >> 26;
        d[0] &= 0x3ffffff;
        self.h = d
    }
    fn put(&mut self, d: &[u8]) {
        for &x in d {
            self.b[self.n] = x;
            self.n += 1;
            if self.n == 16 {
                let mut m = [1; 17];
                m[..16].copy_from_slice(&self.b);
                self.step(&m);
                self.n = 0
            }
        }
    }
    fn pad(&mut self) {
        while self.n != 0 {
            self.put(&[0])
        }
    }
    fn end(mut self) -> [u8; 16] {
        let mut h = self.h;
        for _ in 0..2 {
            let mut c = 0;
            for i in 0..5 {
                h[i] += c;
                c = h[i] >> 26;
                h[i] &= 0x3ffffff
            }
            h[0] += c * 5
        }
        let mut g = h;
        let mut c = 5;
        for i in 0..5 {
            g[i] += c;
            c = g[i] >> 26;
            g[i] &= 0x3ffffff
        }
        let m = 0u64.wrapping_sub(c);
        for i in 0..5 {
            h[i] = (g[i] & m) | (h[i] & !m)
        }
        let v = h[0] as u128
            | (h[1] as u128) << 26
            | (h[2] as u128) << 52
            | (h[3] as u128) << 78
            | (h[4] as u128) << 104;
        crate::wipe(&mut self.r);
        v.wrapping_add(u128::from_le_bytes(self.s)).to_le_bytes()
    }
}
fn limbs(b: &[u8; 17]) -> [u64; 5] {
    let v = u128::from_le_bytes(b[..16].try_into().unwrap());
    [
        v as u64 & 0x3ffffff,
        (v >> 26) as u64 & 0x3ffffff,
        (v >> 52) as u64 & 0x3ffffff,
        (v >> 78) as u64 & 0x3ffffff,
        (v >> 104) as u64 | (b[16] as u64) << 24,
    ]
}
fn tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let mut k = block(key, 0, nonce);
    let mut p = Poly::new(&k[..32]);
    crate::wipe(&mut k);
    p.put(aad);
    p.pad();
    p.put(ct);
    p.pad();
    p.put(&(aad.len() as u64).to_le_bytes());
    p.put(&(ct.len() as u64).to_le_bytes());
    p.end()
}
pub fn seal(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], d: &mut [u8]) -> [u8; 16] {
    stream(key, nonce, d);
    tag(key, nonce, aad, d)
}
/// 印が合ったときだけ開く。合わなければ d には触らない
#[must_use]
pub fn open(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], d: &mut [u8], t: &[u8; 16]) -> bool {
    if !crate::same(&tag(key, nonce, aad, d), t) {
        return false;
    }
    stream(key, nonce, d);
    true
}
