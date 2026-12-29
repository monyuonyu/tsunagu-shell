//! 耐久試験: 壊した挨拶と操作の通信を、秒数いっぱい投げる。転んだら種を出して止まる   fuzz 秒 挨拶.bin 証明書 鍵
use std::{
    io::{Read, Write},
    sync::atomic::{AtomicU64, Ordering::*},
    time::{Duration, Instant},
};
use tsunagu_net::{
    core::proto::{Rng, Seen, Server, M1},
    parse, Id, Os, Peer,
};
use tsunagu_tls::{Cert, Tls};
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
struct Io<'a>(&'a [u8], usize);
impl Read for Io<'_> {
    fn read(&mut self, o: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(o)
    }
}
impl Write for Io<'_> {
    fn write(&mut self, d: &[u8]) -> std::io::Result<usize> {
        self.1 += d.len();
        Ok(d.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn hurt(x: &mut X, d: &mut Vec<u8>) {
    for _ in 0..1 + x.below(4) {
        if d.is_empty() {
            return;
        }
        let i = x.below(d.len());
        match x.below(8) {
            0 => d[i] ^= 1 << x.below(8),
            1 => d[i] = [0, 1, 2, 127, 128, 255][x.below(6)],
            2 => d[i] = x.n() as u8,
            3 => d.truncate(i),
            4 => {
                let n = x.below(40);
                let e = (i + n).min(d.len());
                d.drain(i..e);
            }
            5 => {
                let n = x.below(40);
                let v: Vec<u8> = (0..n).map(|_| x.n() as u8).collect();
                d.splice(i..i, v);
            }
            6 if i + 2 < d.len() => {
                let v = (x.below(5) as u16)
                    .wrapping_sub(2)
                    .wrapping_add(u16::from_be_bytes([d[i], d[i + 1]]));
                d[i..i + 2].copy_from_slice(&v.to_be_bytes())
            }
            _ => {
                let j = x.below(d.len());
                d.swap(i, j)
            }
        }
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let secs = Duration::from_secs(a[1].parse().unwrap());
    let ch = std::fs::read(&a[2]).unwrap();
    let rd = |p: &str| std::fs::read_to_string(p).unwrap();
    let c = Cert::load(&rd(&a[3]), &rd(&a[4])).unwrap();
    let t0 = Instant::now();
    let (n, deep, m) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let s0: [u8; 8] = Os.get().unwrap();
    let s0 = u64::from_le_bytes(s0) | 1;
    println!("種 {s0:x}");
    let me = Id::load(&[7; 64]);
    std::thread::scope(|s| {
        for k in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) as u64 {
            let (c, ch, n, deep, m, me) = (&c, &ch, &n, &deep, &m, &me);
            s.spawn(move || {
                let mut x = X(s0.wrapping_mul(2 * k + 1));
                let mut seen = Seen::default();
                let peers = [Peer {
                    fp: [1; 32],
                    psk: [2; 32],
                }];
                while t0.elapsed() < secs {
                    let at = x.0;
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        for _ in 0..200 {
                            let mut b = ch[5..].to_vec();
                            hurt(&mut x, &mut b);
                            if x.below(3) > 0 && b.len() > 4 {
                                let l = (b.len() - 4) as u32;
                                b[1..4].copy_from_slice(&l.to_be_bytes()[1..])
                            }
                            let mut d = Vec::new();
                            let mut p = &b[..];
                            while !p.is_empty() {
                                let z = if x.below(4) == 0 {
                                    1 + x.below(p.len())
                                } else {
                                    p.len()
                                };
                                d.extend_from_slice(&[22, 3, 1]);
                                d.extend_from_slice(&(z as u16).to_be_bytes());
                                d.extend_from_slice(&p[..z]);
                                p = &p[z..]
                            }
                            if x.below(6) == 0 {
                                hurt(&mut x, &mut d)
                            }
                            for _ in 0..x.below(3) {
                                let z = x.below(80);
                                d.extend_from_slice(&[20 + x.below(4) as u8, 3, 3, 0, z as u8]);
                                for _ in 0..z {
                                    d.push(x.n() as u8)
                                }
                            }
                            let mut io = Io(&d, 0);
                            assert!(Tls::accept(&mut io, c, &mut x).is_err());
                            if io.1 > 100 {
                                deep.fetch_add(1, Relaxed);
                            }
                            n.fetch_add(1, Relaxed);
                            for _ in 0..20 {
                                let z = x.below(12);
                                let mut v: Vec<u8> = (0..z).map(|_| x.n() as u8).collect();
                                if z > 0 {
                                    v[0] = 0x10 + x.below(8) as u8
                                }
                                let _ = parse(&v);
                                m.fetch_add(1, Relaxed);
                            }
                            let mut k = [0; M1];
                            x.fill(&mut k);
                            assert!(Server::knock(
                                me,
                                &peers,
                                &mut seen,
                                &k,
                                1_800_000_000,
                                &mut x
                            )
                            .is_none());
                            m.fetch_add(1, Relaxed);
                        }
                    }));
                    if r.is_err() {
                        println!("転んだ 種 {at:x}");
                        std::process::exit(1)
                    }
                }
            });
        }
    });
    println!(
        "転ばず {} 秒: TLS {} 回（うち奥まで {} 回）、操作の通信 {} 回",
        secs.as_secs(),
        n.into_inner(),
        deep.into_inner(),
        m.into_inner()
    )
}
