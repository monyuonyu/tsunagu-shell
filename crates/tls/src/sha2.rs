//! SHA-256・HMAC・HKDF（TLS 1.3 の形）
use tsunagu_core::hash::{IV, K};
pub type H = [u8; 32]; // SHA-256 の定数は、SHA-512 の定数の上 32 ビットと同じ
fn block(h: &mut [u32; 8], b: &[u8]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes(b[4 * i..4 * i + 4].try_into().unwrap())
    }
    for i in 16..64 {
        let (a, b) = (w[i - 15], w[i - 2]);
        w[i] = w[i - 16]
            .wrapping_add(w[i - 7])
            .wrapping_add(a.rotate_right(7) ^ a.rotate_right(18) ^ a >> 3)
            .wrapping_add(b.rotate_right(17) ^ b.rotate_right(19) ^ b >> 10)
    }
    let mut v = *h;
    for i in 0..64 {
        let [a, b, c, d, e, f, g, x] = v;
        let t = x
            .wrapping_add(e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25))
            .wrapping_add(e & f ^ !e & g)
            .wrapping_add((K[i] >> 32) as u32)
            .wrapping_add(w[i]);
        let u = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22))
            .wrapping_add(a & b ^ a & c ^ b & c);
        v = [t.wrapping_add(u), a, b, c, d.wrapping_add(t), e, f, g]
    }
    for i in 0..8 {
        h[i] = h[i].wrapping_add(v[i])
    }
}
pub fn sha256(d: &[&[u8]]) -> H {
    let mut h = IV.map(|x| (x >> 32) as u32);
    let mut b = [0u8; 64];
    let (mut p, mut n) = (0, 0u64);
    for x in d.iter().flat_map(|x| x.iter()) {
        b[p] = *x;
        p += 1;
        n += 8;
        if p == 64 {
            block(&mut h, &b);
            p = 0
        }
    }
    b[p] = 0x80;
    b[p + 1..].fill(0);
    if p >= 56 {
        block(&mut h, &b);
        b = [0; 64]
    }
    b[56..].copy_from_slice(&n.to_be_bytes());
    block(&mut h, &b);
    let mut o = [0; 32];
    for i in 0..8 {
        o[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes())
    }
    o
}
/// 鍵は 64 バイトまで（この使い方では 32 か 0 だけ）
pub fn hmac(k: &[u8], d: &[&[u8]]) -> H {
    let (mut i, mut o) = ([0x36u8; 64], [0x5cu8; 64]);
    for (n, x) in k.iter().enumerate() {
        i[n] ^= x;
        o[n] ^= x
    }
    let mut v = vec![&i[..]];
    v.extend_from_slice(d);
    let r = sha256(&[&o, &sha256(&v)]);
    tsunagu_core::wipe(&mut i);
    tsunagu_core::wipe(&mut o);
    r
}
pub fn label<const N: usize>(k: &H, l: &str, ctx: &[u8]) -> [u8; N] {
    const { assert!(N <= 32) }
    hmac(
        k,
        &[
            &(N as u16).to_be_bytes(),
            &[l.len() as u8 + 6],
            b"tls13 ",
            l.as_bytes(),
            &[ctx.len() as u8],
            ctx,
            &[1],
        ],
    )[..N]
        .try_into()
        .unwrap()
}
