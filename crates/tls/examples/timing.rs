//! 時間の漏れの検査（dudect の考え方）: 秘密が「いつも同じ」組と「毎回ちがう」組をまぜて測り、平均の差を Welch の t で見る。|t| が 4.5 を超えて回数とともに育つなら漏れの疑い
#![cfg_attr(not(target_arch = "x86_64"), allow(unused))]
#[cfg(target_arch = "x86_64")]
mod go {
    use std::{
        arch::x86_64::{_mm_lfence, _rdtsc},
        hint::black_box as bb,
    };
    use tsunagu_net::{
        core::{chapoly, curve, mlkem, proto::Rng, same},
        Os,
    };
    use tsunagu_tls::{mlkem768, p256::Key};
    fn now() -> u64 {
        unsafe {
            _mm_lfence();
            let t = _rdtsc();
            _mm_lfence();
            t
        }
    }
    fn r<const N: usize>() -> [u8; N] {
        Os.get().unwrap()
    }
    fn check<T>(name: &str, n: usize, mk: impl Fn(bool) -> T, f: impl Fn(&T)) -> f64 {
        let mut v = [Vec::new(), Vec::new()];
        let mut left = n;
        while left > 0 {
            let k = left.min(512);
            left -= k;
            let b = r::<512>();
            let x: Vec<(usize, T)> = (0..k)
                .map(|i| {
                    let c = (b[i] & 1) as usize;
                    (c, mk(c == 1))
                })
                .collect();
            for (c, x) in &x {
                let t = now();
                f(x);
                v[*c].push(now() - t)
            }
        }
        let mut all = [&v[0][..], &v[1][..]].concat();
        all.sort_unstable();
        let mut worst = 0f64;
        for q in [50, 75, 90, 99, 100] {
            let cut = all[(all.len() - 1) * q / 100];
            let s = |v: &[u64]| {
                let w: Vec<f64> = v.iter().filter(|x| **x <= cut).map(|x| *x as f64).collect();
                let m = w.iter().sum::<f64>() / w.len() as f64;
                (
                    m,
                    w.iter().map(|x| (x - m).powi(2)).sum::<f64>()
                        / (w.len() as f64 - 1.0)
                        / w.len() as f64,
                )
            };
            let ((a, va), (b, vb)) = (s(&v[0]), s(&v[1]));
            let t = (a - b) / (va + vb).sqrt();
            if t.abs() > worst.abs() && q < 100 {
                worst = t
            }
        }
        println!(
            "{name:32} {n:8} 回  t = {worst:7.2}  {}",
            if worst.abs() < 4.5 {
                "差なし"
            } else {
                "差あり"
            }
        );
        worst
    }
    pub fn main() {
        let k: usize = std::env::args().nth(1).map_or(1, |x| x.parse().unwrap());
        let fix: [u8; 32] = r();
        let pick = |c: bool| if c { r::<32>() } else { fix };
        let u = curve::x25519_base(&r());
        check(
            "（物差し）早く抜ける比べ方",
            200_000 * k,
            |c| {
                let a = [1u8; 1024];
                let mut b = a;
                b[if c { 1000 } else { 0 }] = 2;
                (a, b)
            },
            |x| {
                bb(x.0.iter().zip(&x.1).all(|(a, b)| bb(*a) == bb(*b)));
            },
        );
        check(
            "same（印の比べ）",
            200_000 * k,
            |c| {
                let a = [1u8; 1024];
                let mut b = a;
                b[if c { 1000 } else { 0 }] = 2;
                (a, b)
            },
            |x| {
                bb(same(&x.0, &x.1));
            },
        );
        check("X25519 秘密の値", 20_000 * k, pick, |x| {
            bb(curve::x25519(x, &u));
        });
        check(
            "X25519 0 の多い値",
            20_000 * k,
            |c| {
                if c {
                    r()
                } else {
                    let mut z = [0; 32];
                    z[3] = 1;
                    z
                }
            },
            |x| {
                bb(curve::x25519(x, &u));
            },
        );
        check(
            "P-256 秘密の値",
            4_000 * k,
            |c| {
                let mut x = pick(c);
                x[0] &= 127;
                x
            },
            |x| {
                bb(Key::new(x));
            },
        );
        check(
            "P-256 0 の多い値",
            4_000 * k,
            |c| {
                if c {
                    let mut x = r::<32>();
                    x[0] &= 127;
                    x
                } else {
                    let mut z = [0; 32];
                    z[31] = 3;
                    z
                }
            },
            |x| {
                bb(Key::new(x));
            },
        );
        check(
            "Ed25519 の署名",
            10_000 * k,
            |c| {
                let s = pick(c);
                (s, curve::ed_pub(&s))
            },
            |x| {
                bb(curve::ed_sign(&x.0, &x.1, b"0123456789"));
            },
        );
        let (ek, dk) = mlkem::keygen(&r(), &r());
        let good = mlkem::encaps(&ek, &r()).unwrap().0;
        check(
            "ML-KEM-1024 正しい包み／壊した包み",
            10_000 * k,
            |c| {
                let mut x = good;
                if c {
                    x[r::<1>()[0] as usize] ^= 1
                }
                x
            },
            |x| {
                bb(mlkem::decaps(&dk, x));
            },
        );
        check(
            "ML-KEM-1024 同じ包み／別の包み",
            10_000 * k,
            |c| {
                if c {
                    mlkem::encaps(&ek, &r()).unwrap().0
                } else {
                    good
                }
            },
            |x| {
                bb(mlkem::decaps(&dk, x));
            },
        );
        let (e7, _) = mlkem768::keygen(&r(), &r());
        check("ML-KEM-768 包む秘密", 10_000 * k, pick, |x| {
            bb(mlkem768::encaps(&e7, x));
        });
        check("ChaCha20-Poly1305 鍵", 100_000 * k, pick, |x| {
            let mut d = [7u8; 1024];
            bb(chapoly::seal(x, &[0; 12], &[], &mut d));
        });
    }
}
#[cfg(target_arch = "x86_64")]
fn main() {
    go::main()
}
#[cfg(not(target_arch = "x86_64"))]
fn main() {
    println!("この機械では測れません（x86_64 の時計を使います）")
}
