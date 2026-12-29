//! 小さな PNG の読み書き（8 ビットの RGB・RGBA だけ。飛び越しの無い物）。クリップボードの画像を渡すため
const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
pub const MAX: usize = 64 << 20; // 開いた後の大きさの上限（ドットの数）
/// 続きの CRC-32（zip でも使う）。最初は 0
pub fn crc_more(c: u32, d: &[u8]) -> u32 {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        std::array::from_fn(|i| {
            (0..8).fold(i as u32, |c, _| {
                if c & 1 != 0 {
                    0xedb8_8320 ^ c >> 1
                } else {
                    c >> 1
                }
            })
        })
    });
    !d.iter()
        .fold(!c, |c, b| t[((c ^ *b as u32) & 255) as usize] ^ c >> 8)
}
fn crc(d: &[&[u8]]) -> u32 {
    d.iter().fold(0, |c, d| crc_more(c, d))
}
fn adler(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for c in d.chunks(5000) {
        for x in c {
            a += *x as u32;
            b += a
        }
        a %= 65521;
        b %= 65521
    }
    b << 16 | a
}
const LB: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LX: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DB: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DX: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
struct Out {
    o: Vec<u8>,
    a: u64,
    n: u32,
}
impl Out {
    fn put(&mut self, v: u32, n: u32) {
        self.a |= (v as u64) << self.n;
        self.n += n;
        while self.n >= 8 {
            self.o.push(self.a as u8);
            self.a >>= 8;
            self.n -= 8
        }
    }
    fn rev(&mut self, v: u32, n: u32) {
        self.put(v.reverse_bits() >> (32 - n), n)
    }
    fn sym(&mut self, s: u32) {
        match s {
            0..=143 => self.rev(0x30 + s, 8),
            144..=255 => self.rev(0x190 + s - 144, 9),
            256..=279 => self.rev(s - 256, 7),
            _ => self.rev(0xc0 + s - 280, 8),
        }
    }
}
/// 決まった符号表だけを使う deflate（画面の画像なら、これで十分に小さい）
fn deflate(d: &[u8]) -> Vec<u8> {
    let mut o = Out {
        o: vec![0x78, 0x01],
        a: 0,
        n: 0,
    };
    o.put(3, 3);
    let mut head = vec![u32::MAX; 1 << 15];
    let mut prev = vec![u32::MAX; d.len().min(32768)];
    let h = |i: usize| {
        ((d[i] as u32 | (d[i + 1] as u32) << 8 | (d[i + 2] as u32) << 16).wrapping_mul(0x9e37_79b1)
            >> 17) as usize
    };
    let mut i = 0;
    while i < d.len() {
        let (mut best, mut at) = (0, 0);
        if i + 3 <= d.len() {
            let mut p = head[h(i)];
            for _ in 0..24 {
                if p == u32::MAX || i - p as usize > 32768 {
                    break;
                }
                let q = p as usize;
                let n = d[i..]
                    .iter()
                    .zip(&d[q..])
                    .take(258)
                    .take_while(|(a, b)| a == b)
                    .count();
                if n > best {
                    best = n;
                    at = i - q;
                    if n == 258 {
                        break;
                    }
                }
                p = prev[q & 32767]
            }
        }
        let n = if best >= 4 {
            let l = LB.iter().rposition(|b| *b as usize <= best).unwrap();
            o.sym(257 + l as u32);
            o.put((best - LB[l] as usize) as u32, LX[l] as u32);
            let k = DB.iter().rposition(|b| *b as usize <= at).unwrap();
            o.rev(k as u32, 5);
            o.put((at - DB[k] as usize) as u32, DX[k] as u32);
            best
        } else {
            o.sym(d[i] as u32);
            1
        };
        for j in i..i + n {
            if j + 3 <= d.len() {
                let k = h(j);
                prev[j & 32767] = head[k];
                head[k] = j as u32
            }
        }
        i += n
    }
    o.sym(256);
    if o.n > 0 {
        o.put(0, 8 - o.n)
    }
    let mut v = o.o;
    v.extend_from_slice(&adler(d).to_be_bytes());
    v
}
/// px は上から順の RGB
pub fn encode(w: usize, h: usize, px: &[u8]) -> Vec<u8> {
    assert_eq!(px.len(), w * h * 3);
    let n = w * 3;
    let mut r = Vec::with_capacity((n + 1) * h);
    for y in 0..h {
        let l = &px[y * n..(y + 1) * n];
        if y > 0 && l == &px[(y - 1) * n..y * n] {
            r.push(2);
            r.resize(r.len() + n, 0)
        } else {
            r.push(1);
            r.extend(
                l.iter()
                    .enumerate()
                    .map(|(i, b)| b.wrapping_sub(if i >= 3 { l[i - 3] } else { 0 })),
            )
        }
    }
    let mut o = SIG.to_vec();
    let mut c = |t: &[u8; 4], d: &[u8]| {
        o.extend_from_slice(&(d.len() as u32).to_be_bytes());
        o.extend_from_slice(t);
        o.extend_from_slice(d);
        o.extend_from_slice(&crc(&[t, d]).to_be_bytes())
    };
    c(
        b"IHDR",
        &[
            &(w as u32).to_be_bytes()[..],
            &(h as u32).to_be_bytes(),
            &[8, 2, 0, 0, 0],
        ]
        .concat(),
    );
    c(b"IDAT", &deflate(&r));
    c(b"IEND", &[]);
    o
}

struct In<'a> {
    d: &'a [u8],
    a: u64,
    n: u32,
}
impl In<'_> {
    fn bits(&mut self, n: u32) -> Option<u32> {
        while self.n < n {
            let (b, r) = self.d.split_first()?;
            self.a |= (*b as u64) << self.n;
            self.n += 8;
            self.d = r
        }
        let v = (self.a & ((1u64 << n) - 1)) as u32;
        self.a >>= n;
        self.n -= n;
        Some(v)
    }
}
/// 符号の長さの列から表を作る。余りのある・足りない組み合わせは断る（1 つだけの表は許す）
struct Huff {
    n: [u16; 16],
    s: Vec<u16>,
}
impl Huff {
    pub(crate) fn new(l: &[u8]) -> Option<Huff> {
        let mut n = [0u16; 16];
        for x in l {
            n[*x as usize] += 1
        }
        n[0] = 0;
        let mut left = 1i32;
        for x in &n[1..] {
            left = (left << 1) - *x as i32;
            if left < 0 {
                return None;
            }
        }
        if left > 0 && l.iter().filter(|x| **x > 0).count() > 1 {
            return None;
        }
        let mut at = [0u16; 17];
        for i in 1..16 {
            at[i + 1] = at[i] + n[i]
        }
        let mut s = vec![0; at[16] as usize];
        for (i, x) in l.iter().enumerate() {
            if *x > 0 {
                s[at[*x as usize] as usize] = i as u16;
                at[*x as usize] += 1
            }
        }
        Some(Huff { n, s })
    }
    fn get(&self, i: &mut In) -> Option<u16> {
        let (mut c, mut f, mut k) = (0i32, 0i32, 0i32);
        for n in &self.n[1..] {
            c |= i.bits(1)? as i32;
            let n = *n as i32;
            if c - f < n {
                return self.s.get((k + c - f) as usize).copied();
            }
            k += n;
            f = (f + n) << 1;
            c <<= 1
        }
        None
    }
}
fn inflate(d: &[u8], want: usize) -> Option<Vec<u8>> {
    if d.len() < 6
        || d[0] & 15 != 8
        || (d[0] as u32 * 256 + d[1] as u32) % 31 != 0
        || d[1] & 32 != 0
    {
        return None;
    }
    let mut i = In {
        d: &d[2..],
        a: 0,
        n: 0,
    };
    let mut o: Vec<u8> = Vec::new();
    loop {
        let end = i.bits(1)?;
        match i.bits(2)? {
            0 => {
                let k = i.n % 8;
                i.bits(k)?;
                let n = i.bits(16)? as usize;
                if i.bits(16)? != !n as u32 & 0xffff {
                    return None;
                }
                if o.len() + n > want {
                    return None;
                }
                for _ in 0..n {
                    o.push(i.bits(8)? as u8)
                }
            }
            t @ (1 | 2) => {
                let (l, k) = if t == 1 {
                    let l: Vec<u8> = (0..288)
                        .map(|i| match i {
                            0..=143 => 8,
                            144..=255 => 9,
                            256..=279 => 7,
                            _ => 8,
                        })
                        .collect();
                    (
                        Huff::new(&l)?,
                        Huff {
                            n: {
                                let mut n = [0; 16];
                                n[5] = 30;
                                n
                            },
                            s: (0..30).collect(),
                        },
                    )
                } else {
                    let (a, b, c) = (
                        i.bits(5)? as usize + 257,
                        i.bits(5)? as usize + 1,
                        i.bits(4)? as usize + 4,
                    );
                    if a > 286 || b > 30 {
                        return None;
                    }
                    let mut l = [0u8; 19];
                    for k in [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ]
                    .iter()
                    .take(c)
                    {
                        l[*k] = i.bits(3)? as u8
                    }
                    let h = Huff::new(&l)?;
                    let mut v: Vec<u8> = vec![];
                    while v.len() < a + b {
                        let (x, n) = match h.get(&mut i)? {
                            s @ 0..=15 => (s as u8, 1),
                            16 => (*v.last()?, 3 + i.bits(2)?),
                            17 => (0, 3 + i.bits(3)?),
                            _ => (0, 11 + i.bits(7)?),
                        };
                        v.resize(v.len() + n as usize, x)
                    }
                    if v.len() != a + b || v[256] == 0 {
                        return None;
                    }
                    (Huff::new(&v[..a])?, Huff::new(&v[a..])?)
                };
                loop {
                    match l.get(&mut i)? {
                        s @ 0..=255 => {
                            if o.len() >= want {
                                return None;
                            }
                            o.push(s as u8)
                        }
                        256 => break,
                        s => {
                            let s = s as usize - 257;
                            let n = *LB.get(s)? as usize + i.bits(LX[s] as u32)? as usize;
                            let k = k.get(&mut i)? as usize;
                            let at = *DB.get(k)? as usize + i.bits(DX[k] as u32)? as usize;
                            if at > o.len() || o.len() + n > want {
                                return None;
                            }
                            for _ in 0..n {
                                o.push(o[o.len() - at])
                            }
                        }
                    }
                }
            }
            _ => return None,
        }
        if end == 1 {
            break;
        }
    }
    let k = i.n % 8;
    i.bits(k)?;
    let mut a = 0;
    for _ in 0..4 {
        a = a << 8 | i.bits(8)?
    }
    (a == adler(&o)).then_some(o)
}
/// 返すのは 幅・高さ・上から順の RGB（透けている所は白に重ねる）
pub fn decode(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut d = d.strip_prefix(SIG)?;
    let mut hd: Option<(usize, usize, usize)> = None;
    let mut z = Vec::new();
    loop {
        let n = u32::from_be_bytes(d.get(..4)?.try_into().ok()?) as usize;
        let b = d.get(4..n.checked_add(8)?)?;
        let (t, b) = b.split_at(4);
        if crc(&[t, b]) != u32::from_be_bytes(d.get(n + 8..n + 12)?.try_into().ok()?) {
            return None;
        }
        d = &d[n + 12..];
        match t {
            b"IHDR" if hd.is_none() && n == 13 => {
                let u = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize;
                let (w, h) = (u(0), u(4));
                let c = match b[8..13] {
                    [8, 2, 0, 0, 0] => 3,
                    [8, 6, 0, 0, 0] => 4,
                    _ => return None,
                };
                if w == 0 || h == 0 || w > 32767 || h > 32767 || w * h > MAX {
                    return None;
                }
                hd = Some((w, h, c))
            }
            _ if hd.is_none() => return None,
            b"IDAT" => z.extend_from_slice(b),
            b"IEND" => break,
            _ => {
                if t[0] & 32 == 0 {
                    return None;
                }
            }
        }
    }
    let (w, h, c) = hd?;
    let n = w * c;
    let mut r = inflate(&z, (n + 1) * h)?;
    if r.len() != (n + 1) * h {
        return None;
    }
    let mut o = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let (up, l) = r.split_at_mut(y * (n + 1));
        let up = if y > 0 {
            &up[(y - 1) * (n + 1) + 1..]
        } else {
            &[][..]
        };
        let (f, l) = l[..n + 1].split_first_mut()?;
        for i in 0..n {
            let a = if i >= c { l[i - c] } else { 0 } as i32;
            let b = up.get(i).copied().unwrap_or(0) as i32;
            let e = if i >= c {
                up.get(i - c).copied().unwrap_or(0)
            } else {
                0
            } as i32;
            l[i] = l[i].wrapping_add(match *f {
                0 => 0,
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let (p, q, s) = ((b - e).abs(), (a - e).abs(), (a + b - 2 * e).abs());
                    if p <= q && p <= s {
                        a
                    } else if q <= s {
                        b
                    } else {
                        e
                    }
                }
                _ => return None,
            } as u8)
        }
        for p in l.chunks(c) {
            let a = if c == 4 { p[3] as u32 } else { 255 };
            for v in &p[..3] {
                o.push(((*v as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
            }
        }
    }
    Some((w, h, o))
}
/// Windows のクリップボードの画像（DIB。下から順か上から順の 24・32 ビット）を、上から順の RGB に
pub fn from_dib(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let u = |i: usize| Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?));
    let (hs, w, hh, bits, comp) = (
        u(0)? as usize,
        u(4)? as i32,
        u(8)? as i32,
        u(12)? >> 16,
        u(16)?,
    );
    let (n, h) = (bits as usize / 8, hh.unsigned_abs() as usize);
    if hs < 40
        || w <= 0
        || h == 0
        || w > 32767
        || h > 32767
        || w as usize * h > MAX
        || !matches!(bits, 24 | 32)
        || !matches!(comp, 0 | 3)
        || comp == 3 && u(40)? != 0xff_0000
    {
        return None;
    }
    let w = w as usize;
    let at = hs + if comp == 3 && hs == 40 { 12 } else { 0 } + u(32)? as usize * 4;
    let row = (w * n).div_ceil(4) * 4;
    let px = d.get(at..at.checked_add(row * h)?)?;
    let mut o = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let l = &px[if hh > 0 { h - 1 - y } else { y } * row..];
        for p in l[..w * n].chunks(n) {
            o.extend_from_slice(&[p[2], p[1], p[0]])
        }
    }
    Some((w, h, o))
}
/// その逆（下から順の 24 ビット）
pub fn to_dib(w: usize, h: usize, px: &[u8]) -> Vec<u8> {
    let row = (w * 3).div_ceil(4) * 4;
    let mut b: Vec<u8> = [
        40,
        w as u32,
        h as u32,
        1 | 24 << 16,
        0,
        (row * h) as u32,
        0,
        0,
        0,
        0,
    ]
    .iter()
    .flat_map(|x: &u32| x.to_le_bytes())
    .collect();
    for y in (0..h).rev() {
        let s = b.len();
        for q in px[y * w * 3..(y + 1) * w * 3].chunks(3) {
            b.extend_from_slice(&[q[2], q[1], q[0]])
        }
        b.resize(s + row, 0)
    }
    b
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dib_both_ways() {
        for (w, h) in [(1, 1), (5, 3), (64, 40)] {
            let p: Vec<u8> = (0..w * h * 3).map(|i| (i * 37 >> 2) as u8).collect();
            let d = to_dib(w, h, &p);
            assert_eq!(from_dib(&d), Some((w, h, p)));
            for n in 0..d.len() {
                assert!(from_dib(&d[..n]).is_none())
            }
        }
    }
    #[test]
    fn round() {
        let mut r = 9u64;
        let mut rnd = |n: u64| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            r % n
        };
        for (w, h) in [(1, 1), (7, 3), (300, 200), (64, 500)] {
            let p: Vec<u8> = (0..w * h * 3)
                .map(|i| {
                    if i / 90 % 3 == 0 {
                        rnd(256) as u8
                    } else {
                        (i / 700) as u8
                    }
                })
                .collect();
            let e = encode(w, h, &p);
            assert!(decode(&e) == Some((w, h, p)), "{w}x{h}")
        }
        let e = encode(40, 30, &vec![200; 3600]);
        assert!(e.len() < 200);
        let mut n = 0;
        for _ in 0..60_000 {
            let mut b = e.clone();
            for _ in 0..1 + rnd(3) {
                let i = rnd(b.len() as u64) as usize;
                b[i] = rnd(256) as u8
            }
            if rnd(4) == 0 {
                b.truncate(rnd(b.len() as u64) as usize)
            }
            n += decode(&b).is_some() as u32;
            let z = &b[SIG.len().min(b.len())..];
            let _ = inflate(z, 5000);
            let mut y = vec![0x78, 0x01];
            y.extend_from_slice(z);
            let _ = inflate(&y, 5000);
        }
        assert!(n < 2000)
    }
}
