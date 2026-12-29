//! 小さな JPEG 書き出し（基本方式、4:2:0）。BGRX の画面の一部をそのまま圧縮する
const ZZ: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
const QY: [u32; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const QC: [u32; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
const DC: [[u8; 16]; 2] = [
    [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0],
];
const DV: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const AY: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
const AC: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77];
const VY: &[u8; 162] = b"\x01\x02\x03\x00\x04\x11\x05\x12\x21\x31\x41\x06\x13\x51\x61\x07\x22\x71\x14\x32\x81\x91\xa1\x08\x23\x42\xb1\xc1\x15\x52\xd1\xf0\x24\x33\x62\x72\x82\x09\x0a\x16\x17\x18\x19\x1a\x25\x26\x27\x28\x29\x2a\x34\x35\x36\x37\x38\x39\x3a\x43\x44\x45\x46\x47\x48\x49\x4a\x53\x54\x55\x56\x57\x58\x59\x5a\x63\x64\x65\x66\x67\x68\x69\x6a\x73\x74\x75\x76\x77\x78\x79\x7a\x83\x84\x85\x86\x87\x88\x89\x8a\x92\x93\x94\x95\x96\x97\x98\x99\x9a\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xb2\xb3\xb4\xb5\xb6\xb7\xb8\xb9\xba\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xe1\xe2\xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xf1\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa";
const VC: &[u8; 162] = b"\x00\x01\x02\x03\x11\x04\x05\x21\x31\x06\x12\x41\x51\x07\x61\x71\x13\x22\x32\x81\x08\x14\x42\x91\xa1\xb1\xc1\x09\x23\x33\x52\xf0\x15\x62\x72\xd1\x0a\x16\x24\x34\xe1\x25\xf1\x17\x18\x19\x1a\x26\x27\x28\x29\x2a\x35\x36\x37\x38\x39\x3a\x43\x44\x45\x46\x47\x48\x49\x4a\x53\x54\x55\x56\x57\x58\x59\x5a\x63\x64\x65\x66\x67\x68\x69\x6a\x73\x74\x75\x76\x77\x78\x79\x7a\x82\x83\x84\x85\x86\x87\x88\x89\x8a\x92\x93\x94\x95\x96\x97\x98\x99\x9a\xa2\xa3\xa4\xa5\xa6\xa7\xa8\xa9\xaa\xb2\xb3\xb4\xb5\xb6\xb7\xb8\xb9\xba\xc2\xc3\xc4\xc5\xc6\xc7\xc8\xc9\xca\xd2\xd3\xd4\xd5\xd6\xd7\xd8\xd9\xda\xe2\xe3\xe4\xe5\xe6\xe7\xe8\xe9\xea\xf2\xf3\xf4\xf5\xf6\xf7\xf8\xf9\xfa";
type Huff = [(u16, u8); 256];
fn huff(n: &[u8; 16], v: &[u8]) -> Huff {
    let mut t = [(0, 0); 256];
    let (mut c, mut k) = (0u16, 0);
    for l in 0..16 {
        for _ in 0..n[l] {
            t[v[k] as usize] = (c, l as u8 + 1);
            c += 1;
            k += 1
        }
        c <<= 1
    }
    t
}
struct Bits {
    o: Vec<u8>,
    a: u32,
    n: u32,
}
impl Bits {
    fn put(&mut self, v: u32, n: u32) {
        self.a = self.a << n | v & ((1 << n) - 1);
        self.n += n;
        while self.n >= 8 {
            let b = (self.a >> (self.n - 8)) as u8;
            self.o.push(b);
            if b == 255 {
                self.o.push(0)
            }
            self.n -= 8
        }
        self.a &= (1 << self.n) - 1
    }
}
fn dct(d: &mut [f32; 64]) {
    for p in 0..2 {
        let (s, t) = if p == 0 { (1, 8) } else { (8, 1) };
        for i in 0..8 {
            let g = |k: usize| d[i * t + k * s];
            let (a0, a7, a1, a6, a2, a5, a3, a4) = (
                g(0) + g(7),
                g(0) - g(7),
                g(1) + g(6),
                g(1) - g(6),
                g(2) + g(5),
                g(2) - g(5),
                g(3) + g(4),
                g(3) - g(4),
            );
            let (b0, b3, b1, b2) = (a0 + a3, a0 - a3, a1 + a2, a1 - a2);
            let z = (b2 + b3) * 0.707_106_77;
            let (c0, c1, c2) = (a4 + a5, a5 + a6, a6 + a7);
            let z5 = (c0 - c2) * 0.382_683_43;
            let z2 = 0.541_196_1 * c0 + z5;
            let z4 = 1.306_563 * c2 + z5;
            let z3 = c1 * 0.707_106_77;
            let (z11, z13) = (a7 + z3, a7 - z3);
            for (k, v) in [
                (0, b0 + b1),
                (4, b0 - b1),
                (2, b3 + z),
                (6, b3 - z),
                (5, z13 + z2),
                (3, z13 - z2),
                (1, z11 + z4),
                (7, z11 - z4),
            ] {
                d[i * t + k * s] = v
            }
        }
    }
}
fn unit(b: &mut Bits, d: &mut [f32; 64], q: &[f32; 64], last: &mut i32, dc: &Huff, ac: &Huff) {
    let mut z = [0i32; 64];
    let near = |v: f32| (v + 0.5f32.copysign(v)) as i32;
    if d.iter().all(|v| *v == d[0]) {
        z[0] = near(d[0] * 64.0 * q[0])
    } else {
        dct(d);
        for (z, &k) in z.iter_mut().zip(&ZZ) {
            *z = near(d[k] * q[k])
        }
    } // 1 色のマスは計算しなくても答えが分かる
    let bits = |v: i32| 32 - v.unsigned_abs().leading_zeros();
    let val = |v: i32, n: u32| (if v < 0 { v - 1 } else { v }) as u32 & ((1u32 << n) - 1);
    let e = z[0] - *last;
    *last = z[0];
    let n = bits(e);
    let (c, l) = dc[n as usize];
    b.put(c as u32, l as u32);
    if n > 0 {
        b.put(val(e, n), n)
    }
    let end = (1..64).rev().find(|&i| z[i] != 0).unwrap_or(0);
    let mut run = 0;
    for &v in &z[1..=end] {
        if v == 0 {
            run += 1;
            continue;
        }
        while run > 15 {
            let (c, l) = ac[0xf0];
            b.put(c as u32, l as u32);
            run -= 16
        }
        let n = bits(v);
        let (c, l) = ac[(run << 4 | n) as usize];
        b.put(c as u32, l as u32);
        b.put(val(v, n), n);
        run = 0
    }
    if end < 63 {
        let (c, l) = ac[0];
        b.put(c as u32, l as u32)
    }
}
/// px は 1 行 stride バイトの BGRX。そのうち (x, y) から w×h を圧縮する。quality は 1〜100
pub fn encode(
    px: &[u8],
    stride: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    quality: u8,
) -> Vec<u8> {
    static T: std::sync::OnceLock<[Huff; 4]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        [
            huff(&DC[0], &DV),
            huff(&DC[1], &DV),
            huff(&AY, VY),
            huff(&AC, VC),
        ]
    });
    let ql = quality.clamp(1, 100) as u32;
    let sc = if ql < 50 { 5000 / ql } else { 200 - 2 * ql };
    let tb = |t: &[u32; 64]| t.map(|v| ((v * sc + 50) / 100).clamp(1, 255));
    let (qy, qc) = (tb(&QY), tb(&QC));
    const A: [f32; 8] = [
        1.0,
        1.387_039_8,
        1.306_563,
        1.175_875_6,
        1.0,
        0.785_694_96,
        0.541_196_1,
        0.275_899_38,
    ];
    let f = |q: &[u32; 64]| {
        let mut r = [0f32; 64];
        for i in 0..64 {
            r[i] = 1.0 / (q[i] as f32 * A[i / 8] * A[i % 8] * 8.0)
        }
        r
    };
    let (fy, fc) = (f(&qy), f(&qc));
    let mut o = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00".to_vec();
    for (i, q) in [&qy, &qc].into_iter().enumerate() {
        o.extend_from_slice(&[0xff, 0xdb, 0, 67, i as u8]);
        o.extend(ZZ.iter().map(|&z| q[z] as u8))
    }
    o.extend_from_slice(&[
        0xff,
        0xc0,
        0,
        17,
        8,
        (h >> 8) as u8,
        h as u8,
        (w >> 8) as u8,
        w as u8,
        3,
        1,
        0x22,
        0,
        2,
        0x11,
        1,
        3,
        0x11,
        1,
    ]);
    for (c, n, v) in [
        (0u8, &DC[0], &DV[..]),
        (0x10, &AY, &VY[..]),
        (1, &DC[1], &DV[..]),
        (0x11, &AC, &VC[..]),
    ] {
        o.extend_from_slice(&[0xff, 0xc4, 0, (19 + v.len()) as u8, c]);
        o.extend_from_slice(n);
        o.extend_from_slice(v)
    }
    o.extend_from_slice(&[0xff, 0xda, 0, 12, 3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);
    let mut b = Bits { o, a: 0, n: 0 };
    let mut l = [0i32; 3];
    for my in (0..h).step_by(16) {
        for mx in (0..w).step_by(16) {
            let mut yy = [[0f32; 64]; 4];
            let (mut cb, mut cr) = ([0f32; 64], [0f32; 64]);
            for j in 0..16 {
                let r = (y + (my + j).min(h - 1)) * stride;
                for i in 0..16 {
                    let p = r + (x + (mx + i).min(w - 1)) * 4;
                    let (bb, g, rr) = (px[p] as f32, px[p + 1] as f32, px[p + 2] as f32);
                    yy[j / 8 * 2 + i / 8][j % 8 * 8 + i % 8] =
                        0.299 * rr + 0.587 * g + 0.114 * bb - 128.0;
                    let k = j / 2 * 8 + i / 2;
                    cb[k] += (-0.168_736 * rr - 0.331_264 * g + 0.5 * bb) * 0.25;
                    cr[k] += (0.5 * rr - 0.418_688 * g - 0.081_312 * bb) * 0.25
                }
            }
            for u in &mut yy {
                unit(&mut b, u, &fy, &mut l[0], &t[0], &t[2])
            }
            unit(&mut b, &mut cb, &fc, &mut l[1], &t[1], &t[3]);
            unit(&mut b, &mut cr, &fc, &mut l[2], &t[1], &t[3])
        }
    }
    if b.n > 0 {
        b.put(0x7f, 8 - b.n)
    }
    b.o.extend_from_slice(&[0xff, 0xd9]);
    b.o
}

// ── 読む側（基本方式だけ）。窓が使う。変な物が来ても落ちずに None
struct Table {
    fast: [u16; 512],
    max: [i32; 17],
    off: [i32; 17],
    v: Vec<u8>,
}
fn table(n: &[u8], v: &[u8]) -> Option<Table> {
    let mut t = Table {
        fast: [0; 512],
        max: [-1; 17],
        off: [0; 17],
        v: v.to_vec(),
    };
    let (mut c, mut k) = (0i32, 0i32);
    for l in 1..=16 {
        t.off[l] = k - c;
        let m = n[l - 1] as i32;
        if c + m > 1 << l {
            return None;
        }
        for i in 0..m {
            if l <= 9 {
                let s = 9 - l;
                for j in 0..1 << s {
                    t.fast[((c + i) << s) as usize + j] =
                        (l as u16) << 8 | v[(k + i) as usize] as u16
                }
            }
        }
        c += m;
        k += m;
        if m > 0 {
            t.max[l] = c - 1
        }
        c <<= 1
    }
    Some(t)
}
struct In<'a> {
    d: &'a [u8],
    i: usize,
    a: u64,
    n: u32,
}
impl In<'_> {
    fn fill(&mut self) {
        while self.n <= 48 {
            let mut b = 0;
            if self.i < self.d.len() {
                b = self.d[self.i];
                if b == 255 {
                    if self.d.get(self.i + 1) == Some(&0) {
                        self.i += 2
                    } else {
                        b = 0;
                        self.d = &self.d[..self.i]
                    }
                } else {
                    self.i += 1
                }
            }
            self.a = self.a << 8 | b as u64;
            self.n += 8
        }
    }
    fn take(&mut self, k: u32) -> i32 {
        if k == 0 {
            return 0;
        }
        if self.n < k {
            self.fill()
        }
        self.n -= k;
        (self.a >> self.n) as i32 & ((1 << k) - 1)
    }
    fn sym(&mut self, t: &Table) -> Option<u8> {
        if self.n < 16 {
            self.fill()
        }
        let f = t.fast[(self.a >> (self.n - 9)) as usize & 511];
        if f > 0 {
            self.n -= f as u32 >> 8;
            return Some(f as u8);
        }
        let w = (self.a >> (self.n - 16)) as i32 & 0xffff;
        for l in 10..=16 {
            let c = w >> (16 - l);
            if c <= t.max[l] {
                self.n -= l as u32;
                return t.v.get((c + t.off[l]) as usize).copied();
            }
        }
        None
    }
    fn num(&mut self, k: u32) -> i32 {
        let v = self.take(k);
        if k > 0 && v < 1 << (k - 1) {
            v - (1 << k) + 1
        } else {
            v
        }
    }
}
fn undo(d: &mut [f32; 64]) {
    for p in 0..2 {
        let (s, t) = if p == 0 { (8, 1) } else { (1, 8) };
        for i in 0..8 {
            let g = |k: usize| d[i * t + k * s];
            let (a, b) = (g(0) + g(4), g(0) - g(4));
            let e = g(2) + g(6);
            let f = (g(2) - g(6)) * 1.414_213_5 - e;
            let (t0, t3, t1, t2) = (a + e, a - e, b + f, b - f);
            let (z13, z10, z11, z12) = (g(5) + g(3), g(5) - g(3), g(1) + g(7), g(1) - g(7));
            let t7 = z11 + z13;
            let z5 = (z10 + z12) * 1.847_759;
            let t6 = z5 - z10 * 2.613_126 - t7;
            let t5 = (z11 - z13) * 1.414_213_5 - t6;
            let t4 = z5 - z12 * 1.082_392_2 - t5;
            for (k, v) in [
                (0, t0 + t7),
                (7, t0 - t7),
                (1, t1 + t6),
                (6, t1 - t6),
                (2, t2 + t5),
                (5, t2 - t5),
                (3, t3 + t4),
                (4, t3 - t4),
            ] {
                d[i * t + k * s] = v
            }
        }
    }
}
/// 幅・高さ・BGRX
pub fn decode(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    const A: [f32; 8] = [
        1.0,
        1.387_039_8,
        1.306_563,
        1.175_875_6,
        1.0,
        0.785_694_96,
        0.541_196_1,
        0.275_899_38,
    ];
    let mut q = [[0f32; 64]; 4];
    let mut h: [Option<Table>; 8] = Default::default();
    let (mut w0, mut h0) = (0, 0);
    let mut cs: Vec<(u8, usize, usize, usize)> = vec![];
    if d.get(..2)? != [0xff, 0xd8] {
        return None;
    }
    let mut i = 2;
    loop {
        let m = d.get(i..i + 4)?;
        if m[0] != 255 {
            return None;
        }
        let n = (m[2] as usize) << 8 | m[3] as usize;
        let mut b = d.get(i + 4..i + 2 + n)?;
        i += 2 + n;
        match m[1] {
            0xdb => {
                while !b.is_empty() {
                    let k = b[0] as usize;
                    if k > 3 || b.len() < 65 {
                        return None;
                    }
                    for j in 0..64 {
                        let z = ZZ[j];
                        q[k][z] = b[1 + j] as f32 * A[z / 8] * A[z % 8] / 8.0
                    }
                    b = &b[65..]
                }
            }
            0xc4 => {
                while !b.is_empty() {
                    let k = b[0];
                    if k & 0xec != 0 || b.len() < 17 {
                        return None;
                    }
                    let n: usize = b[1..17].iter().map(|x| *x as usize).sum();
                    if n > 256 {
                        return None;
                    }
                    h[(k >> 4) as usize * 4 + (k & 3) as usize] =
                        Some(table(&b[1..17], b.get(17..17 + n)?)?);
                    b = &b[17 + n..]
                }
            }
            0xc0 => {
                if !cs.is_empty() || b.len() < 6 || b[0] != 8 || b.len() < 6 + 3 * b[5] as usize {
                    return None;
                }
                h0 = (b[1] as usize) << 8 | b[2] as usize;
                w0 = (b[3] as usize) << 8 | b[4] as usize;
                if w0 == 0 || h0 == 0 || w0 * h0 > 64 << 20 || !matches!(b[5], 1 | 3) {
                    return None;
                }
                for c in b[6..].chunks(3).take(b[5] as usize) {
                    let (x, y) = ((c[1] >> 4) as usize, (c[1] & 15) as usize);
                    if !matches!(x, 1 | 2) || !matches!(y, 1 | 2) || c[2] > 3 {
                        return None;
                    }
                    cs.push((c[0], x, y, c[2] as usize))
                }
            }
            0xda => {
                if cs.is_empty() || b.len() < 1 + 2 * cs.len() || b[0] as usize != cs.len() {
                    return None;
                }
                let (mx, my) = (cs.iter().map(|c| c.1).max()?, cs.iter().map(|c| c.2).max()?);
                let (bw, bh) = (w0.div_ceil(8 * mx), h0.div_ceil(8 * my));
                let mut pl: Vec<Vec<u8>> = cs
                    .iter()
                    .map(|c| vec![0; bw * c.1 * 8 * bh * c.2 * 8])
                    .collect();
                let mut r = In {
                    d: &d[i..],
                    i: 0,
                    a: 0,
                    n: 0,
                };
                let mut last = [0i32; 3];
                for y in 0..bh {
                    for x in 0..bw {
                        for (k, c) in cs.iter().enumerate() {
                            let s = b[2 + k * 2];
                            let (dc, ac) = (
                                h[(s >> 4 & 3) as usize].as_ref()?,
                                h[4 + (s & 3) as usize].as_ref()?,
                            );
                            let q = &q[c.3];
                            let st = bw * c.1 * 8;
                            for v in 0..c.2 {
                                for u in 0..c.1 {
                                    let n = r.sym(dc)?;
                                    if n > 11 {
                                        return None;
                                    }
                                    last[k] = last[k].wrapping_add(r.num(n as u32));
                                    let mut z = [0f32; 64];
                                    z[0] = last[k] as f32 * q[0];
                                    let mut j = 1;
                                    let mut flat = true;
                                    while j < 64 {
                                        let s = r.sym(ac)?;
                                        if s & 15 == 0 {
                                            if s != 0xf0 {
                                                break;
                                            }
                                            j += 16;
                                            continue;
                                        }
                                        j += (s >> 4) as usize;
                                        if j > 63 {
                                            return None;
                                        }
                                        z[ZZ[j]] = r.num((s & 15) as u32) as f32 * q[ZZ[j]];
                                        flat = false;
                                        j += 1
                                    }
                                    let at = (y * c.2 + v) * 8 * st + (x * c.1 + u) * 8;
                                    if flat {
                                        let p = (z[0] + 128.5) as u8;
                                        for l in 0..8 {
                                            pl[k][at + l * st..][..8].fill(p)
                                        }
                                    } else {
                                        undo(&mut z);
                                        for l in 0..8 {
                                            for (o, i) in pl[k][at + l * st..][..8]
                                                .iter_mut()
                                                .zip(&z[l * 8..])
                                            {
                                                *o = (*i + 128.5) as u8
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let mut o = vec![255; w0 * h0 * 4];
                let st = |k: usize| bw * cs[k].1 * 8;
                for y in 0..h0 {
                    let row = &mut o[y * w0 * 4..][..w0 * 4];
                    let ly = &pl[0][y * cs[0].2 / my * st(0)..];
                    if cs.len() == 1 {
                        for x in 0..w0 {
                            row[x * 4..x * 4 + 3].fill(ly[x * cs[0].1 / mx])
                        }
                        continue;
                    }
                    let (cb, cr) = (
                        &pl[1][y * cs[1].2 / my * st(1)..],
                        &pl[2][y * cs[2].2 / my * st(2)..],
                    );
                    for (x, p) in row.chunks_exact_mut(4).enumerate() {
                        let l = ly[x * cs[0].1 / mx] as f32;
                        let (b, r) = (
                            cb[x * cs[1].1 / mx] as f32 - 128.0,
                            cr[x * cs[2].1 / mx] as f32 - 128.0,
                        );
                        p[0] = (l + 1.772 * b + 0.5) as u8;
                        p[1] = (l - 0.344_136 * b - 0.714_136 * r + 0.5) as u8;
                        p[2] = (l + 1.402 * r + 0.5) as u8
                    }
                }
                return Some((w0, h0, o));
            }
            0xc1..=0xcf | 0xdd | 0xd9 => return None,
            _ => (),
        }
    }
}
#[cfg(test)]
mod back {
    use super::*;
    #[test]
    fn round_trip() {
        for (w, h) in [(1, 1), (17, 9), (64, 64), (200, 131)] {
            let mut p = vec![255u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    p[i] = (x * 255 / w) as u8;
                    p[i + 1] = (y * 255 / h) as u8;
                    p[i + 2] = ((x + y) * 255 / (w + h)) as u8
                }
            }
            let (a, b, o) = decode(&encode(&p, w * 4, 0, 0, w, h, 95)).unwrap();
            assert_eq!((a, b), (w, h));
            let e: u64 = p.iter().zip(&o).map(|(a, b)| a.abs_diff(*b) as u64).sum();
            assert!(
                e < (w * h * 4 * 6) as u64,
                "{w}x{h} {e} 平均 {}",
                e as f64 / (w * h * 4) as f64
            )
        }
    }
    #[test]
    fn garbage() {
        let p: Vec<u8> = (0..64 * 64 * 4).map(|i| (i * 7919 >> 3) as u8).collect();
        let j = encode(&p, 256, 0, 0, 64, 64, 60);
        let mut r = 9u64;
        for n in 0..60_000 {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            let mut k = j.clone();
            for s in 0..1 + n % 4 {
                let i = (r >> (s * 12)) as usize % k.len();
                k[i] = (r >> 40) as u8 ^ s as u8
            }
            if n % 5 == 0 {
                k.truncate(r as usize % k.len())
            }
            if let Some((w, h, o)) = decode(&k) {
                assert_eq!(o.len(), w * h * 4)
            }
        }
    }
}
