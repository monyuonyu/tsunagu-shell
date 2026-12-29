//! 耐久試験（握手の奥）: 合言葉の合う相手との握手と会話を、途中で壊す。壊れた物は必ず断り、壊さなければ必ず通り、一度も転ばないこと   soak 秒
use std::{
    sync::atomic::{AtomicU64, Ordering::*},
    time::{Duration, Instant},
};
use tsunagu_net::{core::proto::*, parse, Os};
struct X(u64);
impl X {
    fn n(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.n() >> 8) as usize % n.max(1)
    }
}
impl Rng for X {
    fn fill(&mut self, b: &mut [u8]) -> Option<()> {
        for x in b {
            *x = self.n() as u8
        }
        Some(())
    }
}
fn hurt(x: &mut X, d: &mut Vec<u8>) {
    let o = d.clone();
    while *d == o {
        for _ in 0..1 + x.below(3) {
            let i = x.below(d.len());
            match x.below(5) {
                0 | 1 => {
                    if !d.is_empty() {
                        d[i] ^= 1 << x.below(8)
                    }
                }
                2 => d.truncate(i),
                3 => d.insert(i, x.n() as u8),
                _ => {
                    for b in d.iter_mut().skip(i).take(40) {
                        *b = x.n() as u8
                    }
                }
            }
        }
    }
}
fn once(x: &mut X, s: &Id, c: &Id, n: &AtomicU64) {
    let psk: [u8; 32] = x.get().unwrap();
    let wait = x.below(2) == 0;
    let (ps, pc) = (
        Peer { fp: s.fp(), psk },
        Peer {
            fp: if wait { [0; 32] } else { c.fp() },
            psk,
        },
    );
    let k = x.below(7);
    let (cl, m1) = Client::start(&ps, 1000, x).unwrap();
    let (sv, mut r) = Server::knock(
        s,
        std::slice::from_ref(&pc),
        &mut Seen::default(),
        &m1,
        1000,
        x,
    )
    .expect("正しい 1 通目");
    if k == 0 {
        hurt(x, &mut r);
        assert!(cl.reply(c, &r, x).is_err());
        return;
    }
    let (w, mut m3) = cl.reply(c, &r, x).ok().expect("正しい返事");
    if k == 1 {
        hurt(x, &mut m3);
        assert!(sv.finish(&m3).is_err());
        return;
    }
    let (mut a, mut ok, fp) = sv.finish(&m3).ok().expect("正しい名乗り");
    assert_eq!(fp, c.fp());
    if k == 2 {
        hurt(x, &mut ok);
        assert!(w.done(&ok).is_err());
        return;
    }
    let mut b = w.done(&ok).ok().expect("正しい ok");
    assert_eq!(a.fresh.0, b.fresh.0);
    for i in 0..200 {
        let z = x.below(300);
        let mut p = vec![0; z];
        x.fill(&mut p);
        if z > 0 {
            p[0] = 0x10 + x.below(8) as u8
        }
        let e = b.seal(&p).unwrap();
        let mut d = e[4..].to_vec();
        n.fetch_add(1, Relaxed);
        if i == 199 && k < 6 {
            hurt(x, &mut d);
            assert!(a.open(&mut d).is_err());
            let mut e = b.seal(b"x").unwrap()[4..].to_vec();
            assert!(a.open(&mut e).is_err())
        } else {
            a.open(&mut d).unwrap();
            assert_eq!(d, p);
            let _ = parse(&d);
        }
    }
}
fn main() {
    let t = Duration::from_secs(std::env::args().nth(1).unwrap().parse().unwrap());
    let t0 = Instant::now();
    let s: [u8; 8] = Os.get().unwrap();
    let s = u64::from_le_bytes(s) | 1;
    println!("種 {s:x}");
    let (h, n) = (AtomicU64::new(0), AtomicU64::new(0));
    let (a, b) = (Id::load(&[3; 64]), Id::load(&[4; 64]));
    std::thread::scope(|z| {
        for k in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) as u64 {
            let (h, n, a, b) = (&h, &n, &a, &b);
            z.spawn(move || {
                let mut x = X(s.wrapping_mul(2 * k + 1));
                while t0.elapsed() < t {
                    let at = x.0;
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        once(&mut x, a, b, n)
                    }))
                    .is_err()
                    {
                        println!("だめ 種 {at:x}");
                        std::process::exit(1)
                    }
                    h.fetch_add(1, Relaxed);
                }
            });
        }
    });
    println!(
        "転ばず {} 秒: 握手 {} 回、会話 {} 通",
        t.as_secs(),
        h.into_inner(),
        n.into_inner()
    )
}
