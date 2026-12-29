//! 握手と通信（第 2 版、docs/protocol.md）。入出力は持たない（バイト列を受け取り、返すだけ）ので、Windows でもブラウザでも同じ物が動く。
//! 登録した相手の合言葉が付いていない通信には None を返す＝呼ぶ側は黙って切る
use crate::{
    chapoly, curve,
    hash::{hkdf512, sha3_256, sha3_512},
    mldsa, mlkem, same, wipe,
};
pub const PUB: usize = mldsa::PK + 32;
const AUTH: usize = PUB + mldsa::SIG + 64;
const TAG: usize = 16;
const REKEY: u64 = 1 << 16;
pub const M1: usize = 32 + 8 + mlkem::EK + 32 + TAG;
const M2: usize = mlkem::CT + 32 + 32;
pub const REPLY: usize = M2 + 4 + AUTH + TAG;
pub const M3: usize = 4 + AUTH + TAG;
pub const OK: usize = 4 + 2 + TAG;
pub const MAX: usize = 8 << 20;
const SKEW: u64 = 120;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bad {
    Shape,
    Tampered,
    NotThem,
    Sign,
    TooLong,
    Weak,
}
/// OS の乱数。取れないときは None（鍵を作らない）
pub trait Rng {
    fn fill(&mut self, b: &mut [u8]) -> Option<()>;
    fn get<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut b = [0; N];
        self.fill(&mut b)?;
        Some(b)
    }
}
pub struct Id {
    seed: [u8; 64],
    sk: Box<[u8; mldsa::SK]>,
    pub public: Box<[u8; PUB]>,
}
impl Id {
    pub fn load(seed: &[u8; 64]) -> Id {
        let (p, sk) = mldsa::keygen(seed[..32].try_into().unwrap());
        let mut public = Box::new([0; PUB]);
        public[..mldsa::PK].copy_from_slice(&p);
        public[mldsa::PK..].copy_from_slice(&curve::ed_pub(seed[32..].try_into().unwrap()));
        Id {
            seed: *seed,
            sk: Box::new(sk),
            public,
        }
    }
    pub fn fp(&self) -> [u8; 32] {
        sha3_256(&[&self.public[..]])
    }
}
impl Drop for Id {
    fn drop(&mut self) {
        wipe(&mut self.seed);
        wipe(&mut self.sk[..])
    }
}
/// fp が全部 0 の相手＝登録待ち。その合言葉を知っている最初の 1 台の指紋を、finish のあとに呼ぶ側が書きとめる（一度きり・時間切れは呼ぶ側が守る）
#[derive(Clone)]
pub struct Peer {
    pub fp: [u8; 32],
    pub psk: [u8; 32],
}
impl Drop for Peer {
    fn drop(&mut self) {
        wipe(&mut self.psk)
    }
}

/// 片道の鍵。1 通＝長さ 4 ‖ 暗号文 ‖ 印 16。番号は送らず両側で数える
struct Dir {
    key: [u8; 32],
    n: u64,
}
impl Drop for Dir {
    fn drop(&mut self) {
        wipe(&mut self.key)
    }
}
impl Dir {
    pub(crate) fn new(k: &[u8]) -> Dir {
        Dir {
            key: k.try_into().unwrap(),
            n: 0,
        }
    }
    fn nonce(&mut self) -> [u8; 12] {
        if self.n > 0 && self.n % REKEY == 0 {
            self.key = hkdf512(&[0; 64], &[&self.key], b"tsunagu 2 rekey")
        }
        let mut b = [0; 12];
        b[4..].copy_from_slice(&self.n.to_le_bytes());
        self.n += 1;
        b
    }
}
/// 送る側だけの鍵
pub struct Tx {
    d: Dir,
}
impl Tx {
    pub fn seal(&mut self, m: &[u8]) -> Result<Vec<u8>, Bad> {
        if m.len() > MAX {
            return Err(Bad::TooLong);
        }
        let h = (m.len() as u32).to_le_bytes();
        let mut o = Vec::with_capacity(4 + m.len() + TAG);
        o.extend_from_slice(&h);
        o.extend_from_slice(m);
        let nn = self.d.nonce();
        let t = chapoly::seal(&self.d.key, &nn, &h, &mut o[4..]);
        o.extend_from_slice(&t);
        Ok(o)
    }
}
/// 受ける側だけの鍵。これで送ることはできない（型で分けてある）
pub struct Rx {
    d: Dir,
    dead: bool,
}
impl Rx {
    /// d は暗号文＋印。開けたら本文だけにする。1 度でも失敗したら、その後は全部断る
    pub fn open(&mut self, d: &mut Vec<u8>) -> Result<(), Bad> {
        if self.dead || d.len() < TAG {
            self.dead = true;
            return Err(Bad::Shape);
        }
        let n = d.len() - TAG;
        let t: [u8; TAG] = d[n..].try_into().unwrap();
        let nn = self.d.nonce();
        d.truncate(n);
        if !chapoly::open(&self.d.key, &nn, &(n as u32).to_le_bytes(), d, &t) {
            self.dead = true;
            d.clear();
            return Err(Bad::Tampered);
        }
        Ok(())
    }
}
/// この会話から作った新しい合言葉。登録のとき、コードの合言葉をこれに替える（コードを後から見られても役に立たない）
pub struct Fresh(pub [u8; 32]);
impl Drop for Fresh {
    fn drop(&mut self) {
        wipe(&mut self.0)
    }
}
pub struct Session {
    pub tx: Tx,
    pub rx: Rx,
    pub fresh: Fresh,
}
impl Session {
    pub(crate) fn new(k: &[u8], server: bool) -> Session {
        let (a, b) = if server { (0, 32) } else { (32, 0) };
        Session {
            tx: Tx {
                d: Dir::new(&k[a..a + 32]),
            },
            rx: Rx {
                d: Dir::new(&k[b..b + 32]),
                dead: false,
            },
            fresh: Fresh([0; 32]),
        }
    }
    pub fn seal(&mut self, m: &[u8]) -> Result<Vec<u8>, Bad> {
        self.tx.seal(m)
    }
    pub fn open(&mut self, d: &mut Vec<u8>) -> Result<(), Bad> {
        self.rx.open(d)
    }
    /// 先頭 4 バイトから、続けて読む長さ（本文＋印）を得る
    pub fn need(h: [u8; 4], max: usize) -> Result<usize, Bad> {
        let n = u32::from_le_bytes(h) as usize;
        if n > max {
            Err(Bad::TooLong)
        } else {
            Ok(n + TAG)
        }
    }
    fn open_rec<const N: usize>(&mut self, r: &[u8]) -> Result<Vec<u8>, Bad> {
        if r.len() != 4 + N + TAG || Session::need(r[..4].try_into().unwrap(), N)? != N + TAG {
            return Err(Bad::Shape);
        }
        let mut d = r[4..].to_vec();
        self.open(&mut d)?;
        Ok(d)
    }
}
type T = [u8; 64];
fn note(t: &T, m: &[u8]) -> T {
    sha3_512(&[t, m])
}
fn knock_key(psk: &[u8; 32], nc: &[u8]) -> [u8; 32] {
    hkdf512(nc, &[psk], b"tsunagu 2 knock")
}
fn auth(me: &Id, role: &[u8; 16], t: &T, r: &mut impl Rng) -> Option<Vec<u8>> {
    let m = [&role[..], t].concat();
    let mut a = me.public.to_vec();
    a.extend_from_slice(&mldsa::sign(&me.sk, &r.get()?, &m));
    a.extend_from_slice(&curve::ed_sign(
        me.seed[32..].try_into().unwrap(),
        me.public[mldsa::PK..].try_into().unwrap(),
        &m,
    ));
    Some(a)
}
/// 指紋・ML-DSA・Ed25519 の 3 つとも合ったときだけ通す
fn check(a: &[u8], role: &[u8; 16], t: &T, fp: &[u8; 32]) -> Result<(), Bad> {
    let (p, s) = a.split_at(PUB);
    let (sm, se) = s.split_at(mldsa::SIG);
    let m = [&role[..], t].concat();
    if !same(&sha3_256(&[p]), fp) {
        return Err(Bad::NotThem);
    }
    let x = mldsa::verify(
        p[..mldsa::PK].try_into().unwrap(),
        &m,
        sm.try_into().unwrap(),
    );
    let y = curve::ed_verify(
        p[mldsa::PK..].try_into().unwrap(),
        &m,
        se.try_into().unwrap(),
    );
    if x && y {
        Ok(())
    } else {
        Err(Bad::Sign)
    }
}
/// 渡してよい鍵（指紋 32 ‖ X25519 の公開鍵 32）。両側がこれを交換すれば、秘密を送らずに同じ合言葉を作れる
impl Id {
    fn card_key(&self) -> [u8; 32] {
        hkdf512(&[0; 64], &[&self.seed], b"tsunagu 2 card")
    }
    pub fn card(&self) -> [u8; 64] {
        let mut k = self.card_key();
        let p = curve::x25519_base(&k);
        wipe(&mut k);
        [self.fp(), p].concat().try_into().unwrap()
    }
    /// 相手の渡してよい鍵から、その相手だけとの登録を作る。量子計算機で破れるのは合言葉の 1 枚だけで、会話は ML-KEM が守る
    pub fn with(&self, card: &[u8; 64]) -> Option<Peer> {
        let me = self.card();
        if &me == card || card[..32] == [0; 32] {
            return None;
        }
        let mut k = self.card_key();
        let mut s = curve::x25519(&k, card[32..].try_into().unwrap())?;
        wipe(&mut k);
        let (a, b) = if me[..] < card[..] {
            (&me, card)
        } else {
            (card, &me)
        };
        let psk = hkdf512(&[0; 64], &[&s, a, b], b"tsunagu 2 card psk");
        wipe(&mut s);
        Some(Peer {
            fp: card[..32].try_into().unwrap(),
            psk,
        })
    }
}
const SRV: &[u8; 16] = b"tsunagu 2 server";
const CLI: &[u8; 16] = b"tsunagu 2 client";
fn begin(
    t: &T,
    pq: &mut [u8; 32],
    dh: &mut [u8; 32],
    psk: &[u8; 32],
    server: bool,
) -> (Session, T) {
    let mut k: [u8; 128] = hkdf512(t, &[&pq[..], &dh[..], psk], b"tsunagu 2 handshake");
    wipe(pq);
    wipe(dh);
    let s = Session::new(&k[..64], server);
    let ms = k[64..].try_into().unwrap();
    wipe(&mut k);
    (s, ms)
}
fn talk(t: &T, ms: &mut T, server: bool) -> Session {
    let mut k: [u8; 96] = hkdf512(t, &[&ms[..]], b"tsunagu 2 talk");
    wipe(ms);
    let mut s = Session::new(&k[..64], server);
    s.fresh.0.copy_from_slice(&k[64..]);
    wipe(&mut k);
    s
}

pub struct Client {
    dk: Box<[u8; mlkem::DK]>,
    x: [u8; 32],
    t: T,
    peer: Peer,
}
impl Drop for Client {
    fn drop(&mut self) {
        wipe(&mut self.dk[..]);
        wipe(&mut self.x)
    }
}
pub struct ClientWait {
    s: Session,
}
struct Ms(T);
impl Drop for Ms {
    fn drop(&mut self) {
        wipe(&mut self.0)
    }
}
impl Client {
    pub fn start(server: &Peer, now: u64, r: &mut impl Rng) -> Option<(Client, Vec<u8>)> {
        let (mut d, mut z) = (r.get()?, r.get()?);
        let x: [u8; 32] = r.get()?;
        let nc: [u8; 32] = r.get()?;
        let (ek, dk) = mlkem::keygen(&d, &z);
        wipe(&mut d);
        wipe(&mut z);
        let mut b = now.to_le_bytes().to_vec();
        b.extend_from_slice(&ek);
        b.extend_from_slice(&curve::x25519_base(&x));
        let mut k = knock_key(&server.psk, &nc);
        let tag = chapoly::seal(&k, &[0; 12], &[], &mut b);
        wipe(&mut k);
        let m = [&nc[..], &b, &tag].concat();
        Some((
            Client {
                dk: Box::new(dk),
                x,
                t: note(&[0; 64], &m),
                peer: server.clone(),
            },
            m,
        ))
    }
    /// 機械の返事（REPLY バイト）。本物と確かめてから名乗る（M3 バイト）
    pub fn reply(self, me: &Id, d: &[u8], r: &mut impl Rng) -> Result<(ClientWait, Vec<u8>), Bad> {
        if d.len() != REPLY {
            return Err(Bad::Shape);
        }
        let (m2, a) = d.split_at(M2);
        let t = note(&self.t, m2);
        let mut pq = mlkem::decaps(&self.dk, m2[..mlkem::CT].try_into().unwrap());
        let mut dh = curve::x25519(&self.x, m2[mlkem::CT..mlkem::CT + 32].try_into().unwrap())
            .ok_or(Bad::Weak)?;
        let (mut s, ms) = begin(&t, &mut pq, &mut dh, &self.peer.psk, false);
        let mut ms = Ms(ms);
        let a = s.open_rec::<AUTH>(a)?;
        check(&a, SRV, &t, &self.peer.fp)?;
        let t = note(&t, &a);
        let mine = auth(me, CLI, &t, r).ok_or(Bad::Weak)?;
        let t = note(&t, &mine);
        let out = s.seal(&mine)?;
        Ok((
            ClientWait {
                s: talk(&t, &mut ms.0, false),
            },
            out,
        ))
    }
}
impl ClientWait {
    pub fn done(mut self, d: &[u8]) -> Result<Session, Bad> {
        if self.s.open_rec::<2>(d)? != b"ok" {
            return Err(Bad::Shape);
        }
        Ok(self.s)
    }
}

/// 使い終わった最初の 1 通を覚えておき、録音の使い回しにも黙る
/// since より前に作られた物は断る（起こし直して忘れたあとに、前の録音へ返事をしない）
impl Seen {
    pub fn since(t: u64) -> Seen {
        Seen {
            since: t,
            ..Seen::default()
        }
    }
}
#[derive(Default)]
pub struct Seen {
    q: std::collections::VecDeque<(u64, [u8; 32])>,
    pub since: u64,
    /// 合言葉は合っていたのに、時計のずれで断った秒数（この機械の記録に残すため。相手には言わない）
    pub skew: Option<i64>,
}
pub struct Server {
    s: Session,
    ms: T,
    t: T,
    peer: Peer,
    pub who: usize,
}
impl Drop for Server {
    fn drop(&mut self) {
        wipe(&mut self.ms)
    }
}
impl Server {
    /// 最初の 1 通（M1 バイト）。合言葉・時刻・初めて見る物、の 3 つがそろわなければ None＝黙って切る
    pub fn knock(
        me: &Id,
        peers: &[Peer],
        seen: &mut Seen,
        m: &[u8],
        now: u64,
        r: &mut impl Rng,
    ) -> Option<(Server, Vec<u8>)> {
        if m.len() != M1 {
            return None;
        }
        let (nc, b) = m.split_at(32);
        let (ct, tag) = b.split_at(b.len() - TAG);
        let mut hit = None;
        for (i, p) in peers.iter().enumerate() {
            let mut d = ct.to_vec();
            let mut k = knock_key(&p.psk, nc);
            if chapoly::open(&k, &[0; 12], &[], &mut d, tag.try_into().unwrap()) {
                hit = Some((i, d))
            }
            wipe(&mut k)
        }
        let (who, d) = hit?;
        let at = u64::from_le_bytes(d[..8].try_into().unwrap());
        if now < seen.since {
            seen.since = now + 1
        } // 起動のときに時計が進んでいて、あとで直った。今より前に作られた物は断ったまま、次の秒から受ける
        if at.abs_diff(now) > SKEW {
            seen.skew = Some((at as i64).wrapping_sub(now as i64));
            return None;
        }
        if at < seen.since {
            return None;
        }
        while seen.q.front().is_some_and(|x| x.0 + 2 * SKEW + 1 < now) {
            seen.q.pop_front();
        }
        if seen.q.iter().any(|x| x.1 == nc) {
            return None;
        }
        seen.q.push_back((now, nc.try_into().unwrap()));
        let peer = peers[who].clone();
        let (mut rm, mut y): ([u8; 32], [u8; 32]) = (r.get()?, r.get()?);
        let ns: [u8; 32] = r.get()?;
        let (c, mut pq) = mlkem::encaps(d[8..8 + mlkem::EK].try_into().unwrap(), &rm)?;
        let mut dh = curve::x25519(&y, d[8 + mlkem::EK..].try_into().unwrap())?;
        let mut out = [&c[..], &curve::x25519_base(&y), &ns].concat();
        wipe(&mut rm);
        wipe(&mut y);
        let t = note(&note(&[0; 64], m), &out);
        let (mut s, ms) = begin(&t, &mut pq, &mut dh, &peer.psk, true);
        let a = auth(me, SRV, &t, r)?;
        let t = note(&t, &a);
        out.extend_from_slice(&s.seal(&a).ok()?);
        Some((
            Server {
                s,
                ms,
                t,
                peer,
                who,
            },
            out,
        ))
    }
    /// 戻り値の最後は相手の指紋
    pub fn finish(mut self, d: &[u8]) -> Result<(Session, Vec<u8>, [u8; 32]), Bad> {
        let a = self.s.open_rec::<AUTH>(d)?;
        let fp = sha3_256(&[&a[..PUB]]);
        let want = if self.peer.fp == [0; 32] {
            fp
        } else {
            self.peer.fp
        };
        check(&a, CLI, &self.t, &want)?;
        let t = note(&self.t, &a);
        let mut s = talk(&t, &mut self.ms, true);
        let ok = s.seal(b"ok")?;
        Ok((s, ok, fp))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct R(crate::hash::Sponge);
    impl Rng for R {
        fn fill(&mut self, b: &mut [u8]) -> Option<()> {
            self.0.get(b);
            Some(())
        }
    }
    fn rng(s: u64) -> R {
        let mut h = crate::hash::Sponge::new(136, 0x1f);
        h.put(&s.to_le_bytes()).end();
        R(h)
    }
    struct No;
    impl Rng for No {
        fn fill(&mut self, _: &mut [u8]) -> Option<()> {
            None
        }
    }
    struct W {
        s: Id,
        c: Id,
        e: Id,
        ps: Peer,
        pc: Peer,
    }
    fn world() -> W {
        let mut r = rng(1);
        let (s, c, e) = (
            Id::load(&r.get().unwrap()),
            Id::load(&r.get().unwrap()),
            Id::load(&r.get().unwrap()),
        );
        let psk = r.get().unwrap();
        W {
            ps: Peer { fp: s.fp(), psk },
            pc: Peer { fp: c.fp(), psk },
            s,
            c,
            e,
        }
    }
    fn go(
        w: &W,
        me: &Id,
        n: u64,
        mut f: impl FnMut(usize, &mut Vec<u8>),
    ) -> Result<(Session, Session), usize> {
        let mut r = rng(n);
        let (c, mut a) = Client::start(&w.ps, 1000, &mut r).unwrap();
        f(0, &mut a);
        let (s, mut b) = Server::knock(
            &w.s,
            std::slice::from_ref(&w.pc),
            &mut Seen::default(),
            &a,
            1000,
            &mut r,
        )
        .ok_or(1usize)?;
        f(1, &mut b);
        let (c, mut d) = c.reply(me, &b, &mut r).map_err(|_| 2usize)?;
        f(2, &mut d);
        let (s, mut o, _) = s.finish(&d).map_err(|_| 3usize)?;
        f(3, &mut o);
        Ok((c.done(&o).map_err(|_| 4usize)?, s))
    }
    pub(crate) fn say(a: &mut Session, b: &mut Session, m: &[u8]) {
        let e = a.seal(m).unwrap();
        assert_eq!(
            Session::need(e[..4].try_into().unwrap(), MAX).unwrap(),
            e.len() - 4
        );
        let mut d = e[4..].to_vec();
        b.open(&mut d).unwrap();
        assert_eq!(d, m)
    }
    #[test]
    fn talk_both_ways() {
        let w = world();
        let (mut c, mut s) = go(&w, &w.c, 2, |_, _| ()).ok().unwrap();
        for n in [0, 1, 63, 64, 65, 100_000] {
            say(&mut c, &mut s, &vec![7; n]);
            say(&mut s, &mut c, &vec![9; n])
        }
        for i in 0..66_000u32 {
            say(&mut c, &mut s, &i.to_le_bytes())
        }
        assert!(c.seal(&vec![0; MAX + 1]).is_err())
    }
    #[test]
    fn every_flip_is_found() {
        let w = world();
        let len = [M1, REPLY, M3, OK];
        for k in 0..4 {
            let mut i = 0;
            while i < len[k] {
                let x = go(&w, &w.c, 3, |j, d| {
                    if j == k {
                        d[i] ^= 1 << (i % 8)
                    }
                })
                .err();
                assert_eq!(x, Some(k + 1), "{k} {i}");
                i += if i < 60 || i + 90 > len[k] { 7 } else { 211 }
            }
            for cut in [0, 1, len[k] - 1] {
                assert!(go(&w, &w.c, 3, |j, d| if j == k {
                    d.truncate(cut)
                })
                .is_err())
            }
        }
    }
    #[test]
    fn fresh_secret() {
        let w = world();
        let (c, s) = go(&w, &w.c, 40, |_, _| ()).ok().unwrap();
        assert_eq!(c.fresh.0, s.fresh.0);
        assert_ne!(c.fresh.0, [0; 32]);
        let (d, _) = go(&w, &w.c, 41, |_, _| ()).ok().unwrap();
        assert_ne!(c.fresh.0, d.fresh.0);
        let mut r = rng(9);
        let (_, m) = Client::start(&w.ps, 1000, &mut r).unwrap();
        let k = |since| {
            Server::knock(
                &w.s,
                std::slice::from_ref(&w.pc),
                &mut Seen {
                    since,
                    ..Seen::default()
                },
                &m,
                1000,
                &mut rng(10),
            )
            .is_some()
        };
        assert!(k(1000) && !k(1001));
        let mut seen = Seen::since(9000);
        let mut at = |t: u64, now: u64| {
            let (_, m) = Client::start(&w.ps, t, &mut r).unwrap();
            Server::knock(
                &w.s,
                std::slice::from_ref(&w.pc),
                &mut seen,
                &m,
                now,
                &mut rng(10),
            )
            .is_some()
        };
        assert!(!at(1000, 1000) && !at(1000, 1001) && at(1001, 1001) && at(1050, 1050))
    }
    #[test]
    fn cards() {
        let w = world();
        let (a, b) = (
            w.c.with(&w.s.card()).unwrap(),
            w.s.with(&w.c.card()).unwrap(),
        );
        assert!(
            a.psk == b.psk
                && a.fp == w.s.fp()
                && b.fp == w.c.fp()
                && a.psk != w.e.with(&w.s.card()).unwrap().psk
        );
        let mut v = world();
        v.ps = a;
        v.pc = b;
        assert!(go(&v, &v.c, 60, |_, _| ()).is_ok());
        assert_eq!(go(&v, &v.e, 61, |_, _| ()).err(), Some(3));
        assert!(w.c.with(&w.c.card()).is_none());
        let mut z = w.s.card();
        z[32..].fill(0);
        assert!(w.c.with(&z).is_none())
    }
    #[test]
    fn strangers() {
        let w = world();
        assert_eq!(go(&w, &w.e, 4, |_, _| ()).err(), Some(3));
        let mut v = world();
        v.ps.fp = w.e.fp();
        assert_eq!(go(&v, &w.c, 5, |_, _| ()).err(), Some(2));
        let mut v = world();
        v.ps.psk[0] ^= 1;
        assert_eq!(go(&v, &w.c, 6, |_, _| ()).err(), Some(1));
        let mut m = Id::load(&w.c.seed);
        m.sk = Box::new(*w.e.sk);
        assert_eq!(go(&w, &m, 7, |_, _| ()).err(), Some(3));
        let mut m = Id::load(&w.c.seed);
        m.seed[32..].copy_from_slice(&w.e.seed[32..]);
        assert_eq!(go(&w, &m, 8, |_, _| ()).err(), Some(3));
        assert!(Client::start(&w.ps, 0, &mut No).is_none());
    }
    #[test]
    fn replay_and_clock() {
        let w = world();
        let mut r = rng(9);
        let p = std::slice::from_ref(&w.pc);
        let (_, a) = Client::start(&w.ps, 1000, &mut r).unwrap();
        let mut seen = Seen::default();
        let k =
            |t: u64, seen: &mut Seen, r: &mut R| Server::knock(&w.s, p, seen, &a, t, r).is_some();
        assert!(
            !k(1121, &mut seen, &mut r) && !k(879, &mut seen, &mut r) && k(1100, &mut seen, &mut r)
        );
        for t in [1000, 1100, 1120, 5000] {
            assert!(!k(t, &mut seen, &mut r))
        }
    }
    #[test]
    fn enrol() {
        let mut w = world();
        w.pc.fp = [0; 32];
        let mut r = rng(12);
        let (c, a) = Client::start(&w.ps, 1000, &mut r).unwrap();
        let (s, b) = Server::knock(
            &w.s,
            std::slice::from_ref(&w.pc),
            &mut Seen::default(),
            &a,
            1000,
            &mut r,
        )
        .unwrap();
        let (_, d) = c.reply(&w.e, &b, &mut r).ok().unwrap();
        assert_eq!(s.finish(&d).ok().unwrap().2, w.e.fp())
    }
    #[test]
    fn order_and_death() {
        let w = world();
        let (mut c, mut s) = go(&w, &w.c, 10, |_, _| ()).ok().unwrap();
        let (a, b) = (c.seal(b"1").unwrap(), c.seal(b"2").unwrap());
        assert!(s.open(&mut b[4..].to_vec()).is_err());
        assert!(s.open(&mut a[4..].to_vec()).is_err())
    }
    #[test]
    fn garbage_is_silent() {
        let w = world();
        let mut r = rng(11);
        for i in 0..3000usize {
            let mut g = vec![0; [0, 1, 31, 32, M1 - 1, M1, M1, M1, M1 + 1, 5000][i % 10]];
            r.fill(&mut g).unwrap();
            assert!(Server::knock(
                &w.s,
                std::slice::from_ref(&w.pc),
                &mut Seen::default(),
                &g,
                1000,
                &mut r
            )
            .is_none())
        }
    }
}
