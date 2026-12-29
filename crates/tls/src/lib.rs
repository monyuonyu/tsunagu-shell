//! TLS 1.3 のサーバー側（RFC 8446）。OpenSSL などは使わない。自分で HTTPS を受けるとき（tsh --serve … --web …）と、実験ページで使う。人間の専門家の監査は受けていない
//! 組み合わせは 1 つだけ: X25519MLKEM768・ECDSA P-256・ChaCha20-Poly1305・SHA-256。古い版・再開・0-RTT・相手の証明書は無い
pub mod mlkem768;
pub mod p256;
pub mod sha2;
use sha2::{hmac, label, sha256, H};
use std::{
    io::{Read, Write},
    sync::{Arc, Mutex},
};
use tsunagu_core::{chapoly, curve, proto::Rng, same};
pub(crate) use tsunagu_core::{hash, wipe};
/// 相手に返す断りの番号（RFC 8446 6.2）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bad {
    Closed,
    Unexpected = 10,
    Mac = 20,
    Overflow = 22,
    Handshake = 40,
    Illegal = 47,
    Decode = 50,
    Decrypt = 51,
    Version = 70,
    Internal = 80,
    Alpn = 120,
}
use Bad::*;
type R<T> = Result<T, Bad>;
struct Dir {
    t: H,
    k: [u8; 32],
    iv: [u8; 12],
    n: u64,
}
impl Drop for Dir {
    fn drop(&mut self) {
        wipe(&mut self.t);
        wipe(&mut self.k);
        wipe(&mut self.iv)
    }
}
impl Dir {
    pub(crate) fn new(t: H) -> Dir {
        Dir {
            k: label(&t, "key", &[]),
            iv: label(&t, "iv", &[]),
            t,
            n: 0,
        }
    }
    fn next(&mut self) {
        *self = Dir::new(label(&self.t, "traffic upd", &[]))
    }
    fn nonce(&mut self) -> R<[u8; 12]> {
        let mut v = self.iv;
        for (a, b) in v[4..].iter_mut().zip(self.n.to_be_bytes()) {
            *a ^= b
        }
        self.n = self.n.checked_add(1).ok_or(Internal)?;
        Ok(v)
    }
}
/// 読む係。足りない・余るは、すべて Decode
struct Rd<'a>(&'a [u8]);
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        if n > self.0.len() {
            return Err(Decode);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn num(&mut self, n: usize) -> R<usize> {
        Ok(self.take(n)?.iter().fold(0, |a, x| a << 8 | *x as usize))
    }
    fn vec(&mut self, n: usize) -> R<Rd<'a>> {
        let l = self.num(n)?;
        Ok(Rd(self.take(l)?))
    }
    fn end(&self) -> R<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Decode)
        }
    }
    fn has(mut self, v: usize) -> R<bool> {
        let mut f = false;
        if self.0.is_empty() {
            return Err(Decode);
        }
        while !self.0.is_empty() {
            f |= self.num(2)? == v
        }
        Ok(f)
    }
}
fn v16(d: &[u8]) -> Vec<u8> {
    [&(d.len() as u16).to_be_bytes()[..], d].concat()
}
fn v24(d: &[u8]) -> Vec<u8> {
    [&(d.len() as u32).to_be_bytes()[1..], d].concat()
}
fn msg(t: u8, d: &[u8]) -> Vec<u8> {
    [&[t][..], &v24(d)].concat()
}
fn ext(t: u16, d: &[u8]) -> Vec<u8> {
    [&t.to_be_bytes()[..], &v16(d)].concat()
}
struct Hello<'a> {
    sid: &'a [u8],
    share: &'a [u8],
    alpn: bool,
}
fn hello(d: &[u8]) -> R<Hello<'_>> {
    let mut r = Rd(d);
    if r.num(2)? != 0x303 {
        return Err(Version);
    }
    r.take(32)?;
    let sid = r.vec(1)?.0;
    if sid.len() > 32 {
        return Err(Decode);
    }
    let suite = r.vec(2)?.has(0x1303)?;
    let comp = r.vec(1)?.0;
    if r.0.is_empty() {
        return Err(Version);
    }
    let mut x = r.vec(2)?;
    r.end()?;
    let mut seen = Vec::new();
    let (mut ver, mut grp, mut sig, mut share, mut alpn) = (false, false, false, None, None);
    while !x.0.is_empty() {
        let t = x.num(2)?;
        let mut b = x.vec(2)?;
        if seen.contains(&t) {
            return Err(Illegal);
        }
        if seen.len() > 60 {
            return Err(Decode);
        }
        seen.push(t);
        match t {
            43 => {
                ver = b.vec(1)?.has(0x304)?;
                b.end()?
            }
            10 => {
                grp = b.vec(2)?.has(0x11ec)?;
                b.end()?
            }
            13 => {
                sig = b.vec(2)?.has(0x403)?;
                b.end()?
            }
            51 => {
                let mut k = b.vec(2)?;
                b.end()?;
                let mut g = Vec::new();
                while !k.0.is_empty() {
                    let n = k.num(2)?;
                    let v = k.vec(2)?.0;
                    if g.contains(&n) || g.len() > 20 {
                        return Err(Illegal);
                    }
                    g.push(n);
                    if n == 0x11ec {
                        share = Some(v)
                    }
                }
            }
            16 => {
                let mut l = b.vec(2)?;
                b.end()?;
                let mut f = false;
                while !l.0.is_empty() {
                    let v = l.vec(1)?.0;
                    if v.is_empty() {
                        return Err(Decode);
                    }
                    f |= v == b"http/1.1"
                }
                alpn = Some(f)
            }
            _ => (),
        }
    }
    if !ver {
        return Err(Version);
    }
    if comp != [0] {
        return Err(Illegal);
    }
    if !suite || !sig || !grp || alpn == Some(false) {
        return Err(if alpn == Some(false) && suite && sig && grp {
            Alpn
        } else {
            Handshake
        });
    }
    let share = share.ok_or(Handshake)?;
    if share.len() != mlkem768::EK + 32 {
        return Err(Illegal);
    }
    Ok(Hello {
        sid,
        share,
        alpn: alpn.is_some(),
    })
}
/// サーバーの証明書と鍵（PEM）
pub struct Cert {
    chain: Vec<u8>,
    key: p256::Key,
}
impl Cert {
    pub fn load(cert: &str, key: &str) -> Result<Cert, &'static str> {
        let c = pem(cert, "CERTIFICATE");
        let k = pem(key, "PRIVATE KEY");
        if c.is_empty() {
            return Err("証明書が無い");
        }
        let mut k = k.into_iter().next().ok_or("鍵が無い")?;
        let i = k
            .windows(5)
            .position(|w| w == [2, 1, 1, 4, 32])
            .ok_or("P-256 の鍵ではない")?;
        let d: &[u8; 32] = k.get(i + 5..i + 37).ok_or("鍵が短い")?.try_into().unwrap();
        let key = p256::Key::new(d).ok_or("鍵の値が範囲の外")?;
        wipe(&mut k);
        if !c[0].windows(65).any(|w| w == key.public) {
            return Err("証明書と鍵が組になっていない");
        }
        let l: Vec<u8> = c
            .iter()
            .flat_map(|c| [v24(c), vec![0, 0]].concat())
            .collect();
        Ok(Cert {
            chain: msg(11, &[vec![0], v24(&l)].concat()),
            key,
        })
    }
}
fn pem(s: &str, ty: &str) -> Vec<Vec<u8>> {
    let mut r = Vec::new();
    let mut cur: Option<Vec<u8>> = None;
    for l in s.lines() {
        let l = l.trim();
        if l.starts_with("-----BEGIN") {
            cur = l.contains(ty).then(Vec::new)
        } else if l.starts_with("-----END") {
            if let Some(b) = cur.take() {
                let (mut o, mut a, mut n) = (Vec::new(), 0u32, 0);
                for x in b {
                    let v = match x {
                        b'A'..=b'Z' => x - 65,
                        b'a'..=b'z' => x - 71,
                        b'0'..=b'9' => x + 4,
                        b'+' => 62,
                        b'/' => 63,
                        _ => continue,
                    };
                    a = a << 6 | v as u32;
                    n += 6;
                    if n >= 8 {
                        n -= 8;
                        o.push((a >> n) as u8);
                        a &= (1 << n) - 1
                    }
                }
                r.push(o)
            }
        } else if let Some(b) = &mut cur {
            b.extend_from_slice(l.as_bytes())
        }
    }
    r
}

pub struct Tls<S> {
    s: S,
    rx: Option<Dir>,
    tx: Option<Arc<Mutex<Dir>>>,
    hs: Vec<u8>,
    app: Vec<u8>,
    pos: usize,
    ccs: u8,
    done: bool,
    eof: bool,
}
impl<S: Read + Write> Tls<S> {
    fn put(&mut self, ty: u8, d: &[u8]) -> R<()> {
        self.put2(ty, d, false)
    }
    /// 送る鍵は、番号を付けてから送り終えるまで握る（twin と順番が入れ替わらないように）。next なら、送ったあとに鍵を進める
    fn put2(&mut self, ty: u8, d: &[u8], next: bool) -> R<()> {
        let mut g = match &self.tx {
            Some(k) => Some(k.lock().map_err(|_| Internal)?),
            None => None,
        };
        let mut o = Vec::new();
        for c in d.chunks(16384) {
            match &mut g {
                None => {
                    o.extend_from_slice(&[ty, 3, 3]);
                    o.extend_from_slice(&v16(c))
                }
                Some(k) => {
                    let h = [&[23, 3, 3][..], &((c.len() + 17) as u16).to_be_bytes()].concat();
                    let mut b = [c, &[ty]].concat();
                    let n = k.nonce()?;
                    let t = chapoly::seal(&k.k, &n, &h, &mut b);
                    o.extend_from_slice(&h);
                    o.extend_from_slice(&b);
                    o.extend_from_slice(&t)
                }
            }
        }
        self.s.write_all(&o).map_err(|_| Closed)?;
        if next {
            if let Some(k) = &mut g {
                k.next()
            }
        }
        Ok(())
    }
    /// 書くだけの片割れ（読むと、すぐ終わり）。同じ線の、別の糸で書くため
    pub fn twin(&self, s: S) -> Tls<S> {
        Tls {
            s,
            rx: None,
            tx: self.tx.clone(),
            hs: vec![],
            app: vec![],
            pos: 0,
            ccs: 2,
            done: true,
            eof: true,
        }
    }
    /// 1 レコード。中の種類と中身
    fn rec(&mut self) -> R<(u8, Vec<u8>)> {
        loop {
            let mut h = [0; 5];
            self.s.read_exact(&mut h).map_err(|_| Closed)?;
            let n = u16::from_be_bytes([h[3], h[4]]) as usize;
            if h[1] != 3 || !(20..=23).contains(&h[0]) {
                return Err(Unexpected);
            }
            if n > 16384 + if self.rx.is_some() { 256 } else { 0 } {
                return Err(Overflow);
            }
            let mut d = vec![0; n];
            self.s.read_exact(&mut d).map_err(|_| Closed)?;
            if h[0] == 20 {
                if self.done || d != [1] || self.ccs > 1 {
                    return Err(Unexpected);
                }
                self.ccs += 1;
                continue;
            } // 互換のための飾り。握手中だけ読み飛ばす
            let Some(k) = &mut self.rx else {
                return if h[0] == 23 || n == 0 {
                    Err(Unexpected)
                } else {
                    Ok((h[0], d))
                };
            };
            if h[0] != 23 {
                return Err(Unexpected);
            }
            if n < 17 {
                return Err(Mac);
            }
            let t: [u8; 16] = d[n - 16..].try_into().unwrap();
            d.truncate(n - 16);
            let c = k.nonce()?;
            if !chapoly::open(&k.k, &c, &h, &mut d, &t) {
                return Err(Mac);
            }
            if d.len() > 16385 {
                return Err(Overflow);
            }
            while d.last() == Some(&0) {
                d.pop();
            }
            let ty = d.pop().ok_or(Unexpected)?;
            if d.is_empty() && ty != 23 {
                return Err(Unexpected);
            }
            return Ok((ty, d));
        }
    }
    /// 握手の 1 通（頭 4 バイトつき）。レコードをまたいでもよい
    fn next(&mut self, max: usize) -> R<Vec<u8>> {
        loop {
            if self.hs.len() >= 4 {
                let n = 4 + (Rd(&self.hs[1..4]).num(3)?);
                if n > max {
                    return Err(Decode);
                }
                if self.hs.len() >= n {
                    let r = self.hs.split_off(n);
                    return Ok(std::mem::replace(&mut self.hs, r));
                }
            }
            match self.rec()? {
                (22, d) => self.hs.extend_from_slice(&d),
                (21, _) => return Err(Closed),
                _ => return Err(Unexpected),
            }
        }
    }
    pub fn accept(s: S, c: &Cert, r: &mut impl Rng) -> R<Tls<S>> {
        let mut t = Tls {
            s,
            rx: None,
            tx: None,
            hs: vec![],
            app: vec![],
            pos: 0,
            ccs: 2,
            done: false,
            eof: false,
        };
        match t.shake(c, r) {
            Ok(()) => Ok(t),
            Err(e) => {
                t.alert(e);
                Err(e)
            }
        }
    }
    fn alert(&mut self, e: Bad) {
        if e != Closed {
            let _ = self.put(21, &[2, e as u8]);
        }
        self.eof = true
    }
    fn shake(&mut self, c: &Cert, r: &mut impl Rng) -> R<()> {
        let ch = self.next(16384)?;
        self.ccs = 0;
        if ch[0] != 1 || !self.hs.is_empty() {
            return Err(Unexpected);
        }
        let h = hello(&ch[4..])?;
        let (ek, xp) = h.share.split_at(mlkem768::EK);
        let mut m: [u8; 32] = r.get().ok_or(Internal)?;
        let mut x: [u8; 32] = r.get().ok_or(Internal)?;
        let rnd: [u8; 32] = r.get().ok_or(Internal)?;
        let (ct, mut a) = mlkem768::encaps(ek.try_into().unwrap(), &m).ok_or(Illegal)?;
        let mut b = curve::x25519(&x, xp.try_into().unwrap()).ok_or(Illegal)?;
        let share = [&ct[..], &curve::x25519_base(&x)].concat();
        wipe(&mut m);
        wipe(&mut x);
        let ex = [
            ext(43, &[3, 4]),
            ext(51, &[&[0x11, 0xec][..], &v16(&share)].concat()),
        ]
        .concat();
        let sh = msg(
            2,
            &[
                &[3, 3][..],
                &rnd,
                &[h.sid.len() as u8],
                h.sid,
                &[0x13, 3, 0],
                &v16(&ex),
            ]
            .concat(),
        );
        self.put(22, &sh)?;
        if !h.sid.is_empty() {
            self.put(20, &[1])?
        }
        let e0 = sha256(&[]);
        let z = [0; 32];
        let early = hmac(&z, &[&z]);
        let mut hs = hmac(&label::<32>(&early, "derived", &e0), &[&a, &b]);
        wipe(&mut a);
        wipe(&mut b);
        let mut log = [ch.clone(), sh].concat();
        let th = sha256(&[&log]);
        let mut ck: H = label(&hs, "c hs traffic", &th);
        let mut sk: H = label(&hs, "s hs traffic", &th);
        self.tx = Some(Arc::new(Mutex::new(Dir::new(sk))));
        self.rx = Some(Dir::new(ck));
        let mut f = msg(
            8,
            &v16(&if h.alpn {
                ext(16, &v16(b"\x08http/1.1"))
            } else {
                vec![]
            }),
        );
        f.extend_from_slice(&c.chain);
        let th = sha256(&[&log, &f]);
        let sig = c
            .key
            .sign(
                &sha256(&[&[32; 64], b"TLS 1.3, server CertificateVerify\0", &th]),
                r,
            )
            .ok_or(Internal)?;
        f.extend_from_slice(&msg(15, &[vec![4, 3], v16(&sig)].concat()));
        let fin = hmac(&label::<32>(&sk, "finished", &[]), &[&sha256(&[&log, &f])]);
        f.extend_from_slice(&msg(20, &fin));
        self.put(22, &f)?;
        log.extend_from_slice(&f);
        let th = sha256(&[&log]);
        let mut ms = hmac(&label::<32>(&hs, "derived", &e0), &[&z]);
        wipe(&mut hs);
        let (sa, ca): (H, H) = (
            label(&ms, "s ap traffic", &th),
            label(&ms, "c ap traffic", &th),
        );
        wipe(&mut ms);
        self.tx = Some(Arc::new(Mutex::new(Dir::new(sa))));
        let want = hmac(&label::<32>(&ck, "finished", &[]), &[&th]);
        wipe(&mut ck);
        wipe(&mut sk);
        let m = self.next(4096)?;
        if m[0] != 20 || !self.hs.is_empty() {
            return Err(Unexpected);
        }
        if !same(&m[4..], &want) {
            return Err(Decrypt);
        }
        self.rx = Some(Dir::new(ca));
        self.done = true;
        Ok(())
    }
    fn more(&mut self) -> R<bool> {
        while !self.eof {
            match self.rec()? {
                (23, d) => {
                    if d.is_empty() {
                        continue;
                    }
                    if !self.hs.is_empty() {
                        return Err(Unexpected);
                    }
                    self.app = d;
                    self.pos = 0;
                    return Ok(true);
                }
                (21, d) => {
                    self.eof = true;
                    if d.len() != 2 {
                        return Err(Decode);
                    }
                    if d[1] != 0 {
                        return Err(Closed);
                    }
                }
                (22, d) => {
                    self.hs.extend_from_slice(&d);
                    while self.hs.len() >= 4 {
                        let m = self.next(64)?;
                        if m[0] != 24 {
                            return Err(Unexpected);
                        }
                        if m.len() != 5 || !self.hs.is_empty() {
                            return Err(Decode);
                        }
                        if m[4] > 1 {
                            return Err(Illegal);
                        }
                        self.rx.as_mut().unwrap().next();
                        if m[4] == 1 {
                            self.put2(22, &msg(24, &[0]), true)?
                        }
                    }
                }
                _ => return Err(Unexpected),
            }
        }
        Ok(false)
    }
    pub fn close(&mut self) {
        let _ = self.put(21, &[1, 0]);
    }
    pub fn inner(&mut self) -> &mut S {
        &mut self.s
    }
}
fn io(e: Bad) -> std::io::Error {
    std::io::Error::other(format!("{e:?}"))
}
impl<S: Read + Write> Read for Tls<S> {
    fn read(&mut self, o: &mut [u8]) -> std::io::Result<usize> {
        if o.is_empty() {
            return Ok(0);
        }
        if self.pos == self.app.len()
            && !self.more().map_err(|e| {
                self.alert(e);
                io(e)
            })?
        {
            return Ok(0);
        }
        let n = o.len().min(self.app.len() - self.pos);
        o[..n].copy_from_slice(&self.app[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}
impl<S: Read + Write> Write for Tls<S> {
    fn write(&mut self, d: &[u8]) -> std::io::Result<usize> {
        self.put(23, d).map_err(io)?;
        Ok(d.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.s.flush()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn hx(s: &str) -> Vec<u8> {
        (0..s.len() / 2)
            .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
            .collect()
    }
    #[test]
    fn known() {
        assert_eq!(
            sha256(&[b"abc"]).to_vec(),
            hx("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(
            hmac(b"Jefe", &[b"what do ya want ", b"for nothing?"]).to_vec(),
            hx("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")
        );
        let z = [0; 32];
        let e = hmac(&z, &[&z]);
        assert_eq!(
            label::<32>(&e, "derived", &sha256(&[])).to_vec(),
            hx("6f2615a108c702c5678f54fc9dbab69716c076189c48250cebeac3576c3611ba")
        ); // RFC 8448
        let k = p256::Key::new(
            &hx("c9afa9d845ba75166b5c215767b1d6934e50c3db36e89b127b8a622b120f6721")
                .try_into()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(k.public[1..].to_vec(), hx("60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb67903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299"))
    } // RFC 6979 A.2.5
}
