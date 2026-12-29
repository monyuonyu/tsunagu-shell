//! 小さな QR コード（バイト、誤り訂正 L、1〜10 型）
const EC: [(usize, usize, usize); 10] = [
    (19, 7, 1),
    (34, 10, 1),
    (55, 15, 1),
    (80, 20, 1),
    (108, 26, 1),
    (136, 18, 2),
    (156, 20, 2),
    (194, 24, 2),
    (232, 30, 2),
    (274, 18, 4),
];
const AL: [&[usize]; 10] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
];
fn mul(a: u8, b: u8) -> u8 {
    let (mut r, mut a, mut b) = (0, a, b);
    while b > 0 {
        if b & 1 == 1 {
            r ^= a
        }
        a = a << 1 ^ if a > 127 { 0x1d } else { 0 };
        b >>= 1
    }
    r
}
fn ecc(d: &[u8], n: usize) -> Vec<u8> {
    let mut g = vec![1u8];
    let mut r = 1;
    for _ in 0..n {
        let mut h = vec![0; g.len() + 1];
        for (i, &x) in g.iter().enumerate() {
            h[i] ^= x;
            h[i + 1] ^= mul(x, r)
        }
        g = h;
        r = mul(r, 2)
    }
    let mut m = [d, &vec![0; n][..]].concat();
    for i in 0..d.len() {
        let k = m[i];
        for j in 0..g.len() {
            m[i + j] ^= mul(g[j], k)
        }
    }
    m[d.len()..].to_vec()
}
pub fn make(d: &[u8]) -> Option<Vec<Vec<bool>>> {
    let v = (1..=10).find(|&v| d.len() + if v > 9 { 3 } else { 2 } <= EC[v - 1].0)?;
    let (cap, en, bl) = EC[v - 1];
    let mut bits = vec![false, true, false, false];
    let mut put = |x: u32, n: u32| {
        for i in (0..n).rev() {
            bits.push(x >> i & 1 == 1)
        }
    };
    put(d.len() as u32, if v > 9 { 16 } else { 8 });
    for &x in d {
        put(x as u32, 8)
    }
    for _ in 0..4.min(cap * 8 - bits.len()) {
        bits.push(false)
    }
    while bits.len() % 8 != 0 {
        bits.push(false)
    }
    let mut c: Vec<u8> = bits
        .chunks(8)
        .map(|b| b.iter().fold(0, |a, &x| a << 1 | x as u8))
        .collect();
    let mut p = 0;
    while c.len() < cap {
        c.push([0xec, 0x11][p % 2]);
        p += 1
    }
    let sh = cap / bl;
    let lg = cap % bl;
    let mut bs = Vec::new();
    let mut o = 0;
    for i in 0..bl {
        let n = sh + (i >= bl - lg) as usize;
        bs.push((c[o..o + n].to_vec(), ecc(&c[o..o + n], en)));
        o += n
    }
    let mut s = Vec::new();
    for i in 0..=sh {
        for b in &bs {
            if let Some(&x) = b.0.get(i) {
                s.push(x)
            }
        }
    }
    for i in 0..en {
        for b in &bs {
            s.push(b.1[i])
        }
    }
    let n = 17 + 4 * v;
    let mut m = vec![vec![false; n]; n];
    let mut f = m.clone();
    let mut set = |m: &mut Vec<Vec<bool>>, y: usize, x: usize, b: bool| {
        m[y][x] = b;
        f[y][x] = true
    };
    for (cy, cx) in [(3i32, 3i32), (3, n as i32 - 4), (n as i32 - 4, 3)] {
        for y in -4..=4 {
            for x in -4..=4i32 {
                let (a, b) = (cy + y, cx + x);
                if a >= 0 && b >= 0 && a < n as i32 && b < n as i32 {
                    let r = y.abs().max(x.abs());
                    set(&mut m, a as usize, b as usize, r != 2 && r != 4)
                }
            }
        }
    }
    for i in 8..n - 8 {
        set(&mut m, 6, i, i % 2 == 0);
        set(&mut m, i, 6, i % 2 == 0)
    }
    let al = AL[v - 1];
    for &cy in al {
        for &cx in al {
            if (cy < 9 && (cx < 9 || cx > n - 10)) || (cy > n - 10 && cx < 9) {
                continue;
            }
            for y in 0..5 {
                for x in 0..5 {
                    let r = (y as i32 - 2).abs().max((x as i32 - 2).abs());
                    set(&mut m, cy + y - 2, cx + x - 2, r != 1)
                }
            }
        }
    }
    let bch = |d: u32, g: u32, n: u32| {
        let mut r = d << n;
        let t = 31 - g.leading_zeros();
        while r > 0 && 31 - r.leading_zeros() >= t {
            r ^= g << (31 - r.leading_zeros() - t)
        }
        d << n | r
    };
    if v > 6 {
        let b = bch(v as u32, 0x1f25, 12);
        for i in 0..18 {
            let k = b >> i & 1 == 1;
            set(&mut m, i / 3, n - 11 + i % 3, k);
            set(&mut m, n - 11 + i % 3, i / 3, k)
        }
    }
    let fmt = bch(0b01000, 0x537, 10) ^ 0x5412;
    for i in 0..15 {
        let k = fmt >> i & 1 == 1;
        let y = if i < 6 {
            i
        } else if i < 8 {
            i + 1
        } else {
            n - 15 + i
        };
        set(&mut m, y, 8, k);
        let x = if i < 8 {
            n - 1 - i
        } else if i < 9 {
            7
        } else {
            14 - i
        };
        set(&mut m, 8, x, k)
    }
    set(&mut m, n - 8, 8, true);
    let mut k = 0;
    let mut x = n as i32 - 1;
    let mut up = true;
    while x > 0 {
        if x == 6 {
            x -= 1
        }
        for i in 0..n {
            let y = if up { n - 1 - i } else { i };
            for c in [x as usize, x as usize - 1] {
                if !f[y][c] {
                    let b = s.get(k / 8).is_some_and(|b| b >> (7 - k % 8) & 1 == 1);
                    m[y][c] = b ^ ((y + c) % 2 == 0);
                    k += 1
                }
            }
        }
        up = !up;
        x -= 2
    }
    Some(m)
}
