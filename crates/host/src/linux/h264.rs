//! H.264 の頭を読む（SPS・PPS・スライス）と、参照する絵の覚え方。画面の動画に出てくる形だけ: 1 枚＝1 フレーム・4:2:0 の 8 ビット・I と P だけ。ほかの形は None（呼ぶ側は「開けない」として、絵で送ってもらう）
struct Rd<'a> {
    d: &'a [u8],
    n: usize,
}
impl Rd<'_> {
    fn u(&mut self, k: u32) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..k {
            let b = *self.d.get(self.n / 8)?;
            v = v << 1 | (b >> (7 - self.n % 8) & 1) as u32;
            self.n += 1
        }
        Some(v)
    }
    fn b(&mut self) -> Option<bool> {
        Some(self.u(1)? == 1)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut z = 0;
        while !self.b()? {
            z += 1;
            if z > 31 {
                return None;
            }
        }
        Some(((1u64 << z) - 1 + self.u(z)? as u64) as u32)
    }
    fn se(&mut self) -> Option<i32> {
        let v = self.ue()? as i64;
        i32::try_from(if v & 1 == 1 { (v + 1) / 2 } else { -(v / 2) }).ok()
    }
    /// まだ中身があるか（終わりの印の 1 より前か）
    fn more(&self) -> bool {
        let Some(i) = self.d.iter().rposition(|b| *b != 0) else {
            return false;
        };
        self.n < i * 8 + 7 - self.d[i].trailing_zeros() as usize
    }
}
/// 0 0 3 の 3 を抜く。最初の n バイト分だけでよい
fn plain(d: &[u8], n: usize) -> Vec<u8> {
    let mut o = Vec::with_capacity(d.len().min(n));
    let mut z = 0;
    for &b in d {
        if z >= 2 && b == 3 {
            z = 0;
            continue;
        }
        o.push(b);
        if o.len() >= n {
            break;
        }
        z = if b == 0 { z + 1 } else { 0 }
    }
    o
}
/// 0 0 1 で区切って、中身の範囲を返す
pub fn units(d: &[u8]) -> Vec<&[u8]> {
    let mut v = vec![];
    let (mut i, mut from) = (0, None);
    while i + 3 <= d.len() {
        if d[i + 2] > 1 {
            i += 3
        } else if d[i..i + 3] == [0, 0, 1] {
            if let Some(f) = from {
                v.push(&d[f..i])
            }
            from = Some(i + 3);
            i += 3
        } else {
            i += 1
        }
    }
    if let Some(f) = from {
        v.push(&d[f..])
    }
    v.into_iter()
        .map(|u| &u[..u.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1)])
        .filter(|u| !u.is_empty())
        .collect()
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sps {
    pub mw: u32,
    pub mh: u32,
    pub refs: u32,
    pub fbits: u32,
    pub poc: u32,
    pub pbits: u32,
    pub d8: bool,
    pub gaps: bool,
    /// 見せる所（左・上・幅・高さ）
    pub crop: (u32, u32, u32, u32),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pps {
    pub cabac: bool,
    pub order: bool,
    pub l0: u32,
    pub qp: i32,
    pub qs: i32,
    pub cq: i32,
    pub cq2: i32,
    pub deb: bool,
    pub cons: bool,
    pub red: bool,
    pub t8: bool,
}
pub fn sps(u: &[u8]) -> Option<Sps> {
    let d = plain(u, 4096);
    let mut r = Rd { d: &d, n: 8 };
    let p = r.u(8)?;
    r.u(16)?;
    if r.ue()? != 0 {
        return None;
    }
    if matches!(p, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128) {
        if (r.ue()?, r.ue()?, r.ue()?, r.b()?, r.b()?) != (1, 0, 0, false, false) {
            return None;
        }
    }
    let fbits = r.ue()? + 4;
    let poc = r.ue()?;
    let pbits = match poc {
        0 => r.ue()? + 4,
        2 => 0,
        _ => return None,
    };
    let refs = r.ue()?;
    let gaps = r.b()?;
    let (mw, mh) = (r.ue()?.checked_add(1)?, r.ue()?.checked_add(1)?);
    if !r.b()? || fbits > 16 || pbits > 16 || refs > 16 || mw > 256 || mh > 256 {
        return None;
    }
    let d8 = r.b()?;
    let mut c = [0u32; 4];
    if r.b()? {
        for c in &mut c {
            *c = r.ue()?.checked_mul(2)?
        }
    }
    let (w, h) = (mw * 16, mh * 16);
    let (cw, ch) = (
        w.checked_sub(c[0].checked_add(c[1])?)?,
        h.checked_sub(c[2].checked_add(c[3])?)?,
    );
    if cw == 0 || ch == 0 {
        return None;
    }
    Some(Sps {
        mw,
        mh,
        refs,
        fbits,
        poc,
        pbits,
        d8,
        gaps,
        crop: (c[0], c[2], cw, ch),
    })
}
pub fn pps(u: &[u8]) -> Option<Pps> {
    let d = plain(u, 4096);
    let mut r = Rd { d: &d, n: 8 };
    if (r.ue()?, r.ue()?) != (0, 0) {
        return None;
    }
    let (cabac, order) = (r.b()?, r.b()?);
    if r.ue()? != 0 {
        return None;
    }
    let l0 = r.ue()?;
    r.ue()?;
    if r.b()? {
        return None;
    }
    r.u(2)?;
    let (qp, qs, cq) = (r.se()?, r.se()?, r.se()?);
    let (deb, cons, red) = (r.b()?, r.b()?, r.b()?);
    let (mut t8, mut cq2) = (false, cq);
    if r.more() {
        t8 = r.b()?;
        if r.b()? {
            return None;
        }
        cq2 = r.se()?;
    }
    if l0 > 31 || !(-26..=25).contains(&qp) || cq.abs() > 12 || cq2.abs() > 12 {
        return None;
    }
    Some(Pps {
        cabac,
        order,
        l0,
        qp,
        qs,
        cq,
        cq2,
        deb,
        cons,
        red,
        t8,
    })
}
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Slice {
    pub first: u32,
    pub p: bool,
    pub idr: bool,
    pub isref: bool,
    pub fnum: u32,
    pub lsb: u32,
    pub l0: u32,
    /// 参照の並べ替え（引くか・差）
    pub moves: Vec<(bool, u32)>,
    /// 参照から外す（差）
    pub drop: Vec<u32>,
    pub cabac: u32,
    pub qp: i32,
    pub deb: u32,
    pub a: i32,
    pub b: i32,
    /// 中身が始まるビット（印のバイトを含む・0 0 3 の 3 を抜いて数える）
    pub at: usize,
}
pub fn slice(u: &[u8], s: &Sps, p: &Pps) -> Option<Slice> {
    let d = plain(u, 512);
    let mut r = Rd { d: &d, n: 0 };
    let k = r.u(8)?;
    let mut o = Slice {
        idr: k & 31 == 5,
        isref: k >> 5 & 3 != 0,
        ..Default::default()
    };
    o.first = r.ue()?;
    o.p = match r.ue()? % 5 {
        0 => true,
        2 => false,
        _ => return None,
    };
    if r.ue()? != 0 {
        return None;
    }
    o.fnum = r.u(s.fbits)?;
    if o.idr {
        r.ue()?;
    }
    if s.poc == 0 {
        o.lsb = r.u(s.pbits)?;
        if p.order {
            r.se()?;
        }
    }
    if p.red && r.ue()? != 0 {
        return None;
    }
    o.l0 = p.l0;
    if o.p {
        if r.b()? {
            o.l0 = r.ue()?
        }
        if o.l0 > 31 {
            return None;
        }
        if r.b()? {
            loop {
                match r.ue()? {
                    k @ (0 | 1) => {
                        o.moves.push((k == 0, r.ue()?.checked_add(1)?));
                        if o.moves.len() > 33 {
                            return None;
                        }
                    }
                    3 => break,
                    _ => return None,
                }
            }
        }
    }
    if o.isref {
        if o.idr {
            r.b()?;
            if r.b()? {
                return None;
            }
        } else if r.b()? {
            loop {
                match r.ue()? {
                    0 => break,
                    1 => {
                        o.drop.push(r.ue()?.checked_add(1)?);
                        if o.drop.len() > 33 {
                            return None;
                        }
                    }
                    _ => return None,
                }
            }
        }
    }
    if p.cabac && o.p {
        o.cabac = r.ue()?;
        if o.cabac > 2 {
            return None;
        }
    }
    o.qp = r.se()?;
    if p.deb {
        o.deb = r.ue()?;
        if o.deb > 2 {
            return None;
        }
        if o.deb != 1 {
            o.a = r.se()?;
            o.b = r.se()?;
            if o.a.abs() > 6 || o.b.abs() > 6 {
                return None;
            }
        }
    }
    if o.qp.abs() > 77 || r.n >= u.len() * 8 {
        return None;
    }
    o.at = r.n;
    Some(o)
}
/// 覚えている絵（置き場の番号・フレームの番号・順番）
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pic {
    pub surf: usize,
    pub fnum: u32,
    pub poc: i32,
}
#[derive(Default)]
pub struct Store {
    pub v: Vec<Pic>,
    prev: Option<u32>,
    msb: i32,
    lsb: i32,
    off: i32,
}
impl Store {
    /// いまの絵の順番（POC）。番号が飛んでいたら None（前の絵が足りない）
    pub fn begin(&mut self, s: &Sps, h: &Slice) -> Option<i32> {
        let max = 1u32 << s.fbits;
        if h.idr {
            *self = Store::default();
            self.prev = Some(h.fnum);
            self.lsb = h.lsb as i32;
            return Some(if s.poc == 0 { h.lsb as i32 } else { 0 });
        }
        let prev = self.prev?;
        if h.fnum != prev && h.fnum != (prev + 1) % max {
            return None;
        }
        if h.fnum < prev {
            self.off += max as i32
        }
        self.prev = Some(h.fnum);
        if s.poc == 2 {
            return Some(2 * (self.off + h.fnum as i32) - !h.isref as i32);
        }
        let (m, l) = (1i32 << s.pbits, h.lsb as i32);
        let msb = if l < self.lsb && self.lsb - l >= m / 2 {
            self.msb + m
        } else if l > self.lsb && l - self.lsb > m / 2 {
            self.msb - m
        } else {
            self.msb
        };
        if h.isref {
            self.msb = msb;
            self.lsb = l
        }
        Some(msb + l)
    }
    fn num(&self, p: &Pic, cur: u32, max: i32) -> i32 {
        if p.fnum > cur {
            p.fnum as i32 - max
        } else {
            p.fnum as i32
        }
    }
    /// P の参照の並び（新しい順。並べ替えの頼みがあれば、そのとおりに）
    pub fn list(&self, s: &Sps, h: &Slice) -> Option<Vec<Pic>> {
        let max = 1i32 << s.fbits;
        let mut v = self.v.clone();
        v.sort_by_key(|p| -self.num(p, h.fnum, max));
        if v.is_empty() {
            return None;
        }
        let n = h.l0 as usize + 1;
        let mut pred = h.fnum as i32;
        for (i, (sub, d)) in h.moves.iter().enumerate() {
            let d = i32::try_from(*d).ok().filter(|d| *d <= max)?;
            pred = if *sub { pred - d } else { pred + d }.rem_euclid(max);
            let want = if pred > h.fnum as i32 {
                pred - max
            } else {
                pred
            };
            let p = *self.v.iter().find(|p| self.num(p, h.fnum, max) == want)?;
            let at = i.min(v.len());
            let tail: Vec<Pic> = v
                .split_off(at)
                .into_iter()
                .filter(|q| q.surf != p.surf)
                .collect();
            v.push(p);
            v.extend(tail)
        }
        v.truncate(n);
        Some(v)
    }
    /// 開き終えた絵を覚える。もう使わない物は外す
    pub fn end(&mut self, s: &Sps, h: &Slice, p: Pic) {
        if !h.isref {
            return;
        }
        let max = 1i32 << s.fbits;
        if h.drop.is_empty() {
            while !self.v.is_empty() && self.v.len() >= s.refs.max(1) as usize {
                let i = (0..self.v.len())
                    .min_by_key(|i| self.num(&self.v[*i], h.fnum, max))
                    .unwrap();
                self.v.remove(i);
            }
        } else {
            for d in &h.drop {
                let want = h.fnum as i64 - *d as i64;
                let max = max as i64;
                self.v.retain(|q| {
                    (if q.fnum > h.fnum {
                        q.fnum as i64 - max
                    } else {
                        q.fnum as i64
                    }) != want
                })
            }
            while self.v.len() >= 16 {
                self.v.remove(0);
            }
        }
        self.v.push(p)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn garbage_is_refused_quietly() {
        let mut r = 7u64;
        let mut rnd = || {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            r
        };
        let s = Sps {
            mw: 10,
            mh: 10,
            refs: 2,
            fbits: 8,
            poc: 0,
            pbits: 8,
            d8: true,
            gaps: false,
            crop: (0, 0, 160, 160),
        };
        let p = Pps {
            cabac: true,
            order: false,
            l0: 0,
            qp: 0,
            qs: 0,
            cq: 0,
            cq2: 0,
            deb: true,
            cons: false,
            red: false,
            t8: true,
        };
        let mut st = Store::default();
        for i in 0..200_000 {
            let v: Vec<u8> = (0..rnd() % 40)
                .map(|_| {
                    if i % 3 == 0 {
                        (rnd() % 4) as u8
                    } else {
                        rnd() as u8
                    }
                })
                .collect();
            sps(&v);
            pps(&v);
            for u in units(&v) {
                assert!(!u.is_empty())
            }
            if let Some(h) = slice(&v, &s, &p) {
                if let Some(poc) = st.begin(&s, &h) {
                    st.list(&s, &h);
                    let n = st.v.len();
                    st.end(
                        &s,
                        &h,
                        Pic {
                            surf: n,
                            fnum: h.fnum,
                            poc,
                        },
                    );
                    assert!(st.v.len() <= 16)
                }
            }
        }
    }
    #[test]
    fn order_and_moves() {
        let s = Sps {
            mw: 10,
            mh: 10,
            refs: 3,
            fbits: 4,
            poc: 2,
            pbits: 0,
            d8: true,
            gaps: false,
            crop: (0, 0, 160, 160),
        };
        let mut st = Store::default();
        let h = |n: u32, idr| Slice {
            fnum: n,
            idr,
            isref: true,
            p: !idr,
            l0: 2,
            ..Default::default()
        };
        for i in 0..20u32 {
            let h = h(i % 16, i == 0);
            let poc = st.begin(&s, &h).unwrap();
            assert_eq!(poc, i as i32 * 2);
            st.end(
                &s,
                &h,
                Pic {
                    surf: i as usize,
                    fnum: h.fnum,
                    poc,
                },
            );
            assert!(st.v.len() <= 3)
        }
        let mut n = h(4, false);
        let f = |v: Vec<Pic>| v.iter().map(|p| p.surf).collect::<Vec<_>>();
        assert_eq!(f(st.list(&s, &n).unwrap()), [19, 18, 17]);
        n.moves = vec![(true, 3)];
        assert_eq!(f(st.list(&s, &n).unwrap()), [17, 19, 18]);
        n.fnum = 0;
        assert_eq!(st.v.len(), 3);
        assert!(st.begin(&s, &h(9, false)).is_none())
    }
}
