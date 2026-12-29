//! 普通の TCP で芯を使うための外側（OS の乱数・時刻・待ち時間の制限）と、画面を送るときの 1 通の形
use std::{
    io::{Read, Write},
    net::TcpStream,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tsunagu_core::proto::*;
pub use tsunagu_core::{
    self as core,
    proto::{Id, Peer, Seen},
};
pub mod book;
mod differ;
pub mod jpeg;
mod msg;
mod names;
mod pace;
pub mod png;
pub mod wave;
pub use differ::*;
pub use msg::*;
pub use names::*;
pub use pace::*;
pub struct Os;
impl Rng for Os {
    #[cfg(unix)]
    fn fill(&mut self, b: &mut [u8]) -> Option<()> {
        std::fs::File::open("/dev/urandom").ok()?.read_exact(b).ok()
    }
    #[cfg(windows)]
    fn fill(&mut self, b: &mut [u8]) -> Option<()> {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(h: *mut u8, b: *mut u8, n: u32, f: u32) -> i32;
        }
        (unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), b.len() as u32, 2) } == 0)
            .then_some(())
    }
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
fn take<const N: usize>(s: &mut impl Read) -> Option<Box<[u8; N]>> {
    let mut b: Box<[u8; N]> = vec![0; N].into_boxed_slice().try_into().ok()?;
    s.read_exact(&mut b[..]).ok()?;
    Some(b)
}
/// 決めた時刻までしか待たない読み手。1 バイトずつ送って居座る相手も、時刻が来れば切れる
pub struct Until {
    pub s: TcpStream,
    pub end: Instant,
}
impl Until {
    pub fn new(s: &TcpStream, t: Duration) -> Option<Until> {
        Some(Until {
            s: s.try_clone().ok()?,
            end: Instant::now() + t,
        })
    }
}
impl Read for Until {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let t = self.end.saturating_duration_since(Instant::now());
        if t.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.s.set_read_timeout(Some(t))?;
        self.s.read(b)
    }
}
impl Write for Until {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.s.write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
/// 受ける側。だめなら理由を言わずに None（呼ぶ側はただ閉じる）。最初の 1 通は 4 秒、全部で 12 秒まで。known は、合言葉を知っている相手と分かったときに 1 度呼ぶ
pub fn accept(
    s: &mut TcpStream,
    me: &Id,
    peers: &[Peer],
    seen: &std::sync::Mutex<Seen>,
    known: impl FnOnce(),
) -> Option<(Session, usize, [u8; 32])> {
    s.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
    s.set_nodelay(true).ok()?;
    let mut u = Until::new(s, Duration::from_secs(4))?;
    let m = take::<M1>(&mut u)?;
    let (h, out) = Server::knock(me, peers, &mut *seen.lock().ok()?, &m[..], now(), &mut Os)?;
    known();
    let who = h.who;
    s.write_all(&out).ok()?;
    u.end = Instant::now() + Duration::from_secs(8);
    let d = take::<M3>(&mut u)?;
    let (se, ok, fp) = h.finish(&d[..]).ok()?;
    s.write_all(&ok).ok()?;
    Some((se, who, fp))
}
pub fn connect(s: &mut TcpStream, me: &Id, server: &Peer) -> Option<Session> {
    s.set_nodelay(true).ok()?;
    let mut u = Until::new(s, Duration::from_secs(12))?;
    let (c, m) = Client::start(server, now(), &mut Os)?;
    s.write_all(&m).ok()?;
    let (w, d) = c.reply(me, &take::<REPLY>(&mut u)?[..], &mut Os).ok()?;
    s.write_all(&d).ok()?;
    let r = w.done(&take::<OK>(&mut u)?[..]).ok();
    s.set_read_timeout(None).ok()?;
    r
}
pub fn read(s: &mut TcpStream, se: &mut Rx, max: usize) -> Option<Vec<u8>> {
    let h = take::<4>(s)?;
    let mut d = vec![0; Session::need(*h, max).ok()?];
    s.read_exact(&mut d).ok()?;
    se.open(&mut d).ok()?;
    Some(d)
}
pub fn write(s: &mut TcpStream, se: &mut Tx, m: &[u8]) -> Option<()> {
    s.write_all(&se.seal(m).ok()?).ok()
}

/// 時計のずれで断ったときの、記録に残す言葉
pub fn late(seen: &std::sync::Mutex<Seen>) -> Option<String> {
    let n = seen.lock().ok()?.skew.take()?;
    Some(format!(
        "時計が {} 秒ずれている端末を断った（登録はある。どちらかの時計を合わせる）",
        n.unsigned_abs()
    ))
}
/// 来た線を順に渡す。番号札が足りないなどで受けられないときは、少し休む（休まないと空回りする）
pub fn callers(l: &std::net::TcpListener) -> impl Iterator<Item = TcpStream> + '_ {
    l.incoming().filter_map(|s| {
        s.map_err(|_| std::thread::sleep(Duration::from_millis(50)))
            .ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tcp_and_silence() {
        let mut o = Os;
        let (s, c) = (Id::load(&o.get().unwrap()), Id::load(&o.get().unwrap()));
        let psk = o.get().unwrap();
        let (ps, pc) = (Peer { fp: s.fp(), psk }, Peer { fp: c.fp(), psk });
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let seen = Default::default();
            let mut k = l.accept().unwrap().0;
            let mut se = accept(&mut k, &s, std::slice::from_ref(&pc), &seen, || ())
                .unwrap()
                .0;
            let m = read(&mut k, &mut se.rx, MAX).unwrap();
            write(&mut k, &mut se.tx, &m).unwrap();
            let mut k = l.accept().unwrap().0;
            assert!(accept(&mut k, &s, &[pc], &seen, || ()).is_none())
        });
        let mut k = TcpStream::connect(a).unwrap();
        let mut se = connect(&mut k, &c, &ps).unwrap();
        let m = vec![5; 300_000];
        write(&mut k, &mut se.tx, &m).unwrap();
        assert_eq!(read(&mut k, &mut se.rx, MAX).unwrap(), m);
        let mut k = TcpStream::connect(a).unwrap();
        k.write_all(&[7; M1]).unwrap();
        let mut v = Vec::new();
        let _ = k.read_to_end(&mut v);
        assert!(v.is_empty());
        t.join().unwrap()
    }
    #[test]
    fn bad_input_is_dropped() {
        for d in [
            &[][..],
            &[0x11],
            &[0x11, 0, 0, 0],
            &[0x12, 3, 1],
            &[0x15],
            &[0x15, 0xff],
            &[0x99, 1],
            &[0x17],
            &[0x17, 0xff],
            &[0x18, 1, 1],
            &[0x19; 9],
            &[0x1a],
            &[0x1c; 10],
            &vec![0x17; CLIP + 2],
        ] {
            assert_eq!(parse(d), None)
        }
        assert_eq!(
            parse("\u{17}あ\nい".as_bytes()),
            Some(In::Clip("あ\nい".into()))
        );
        assert_eq!(parse(&[0x18]), Some(In::Want(false)));
        assert_eq!(
            parse("\u{15}日本".as_bytes()),
            Some(In::Text("日本".into()))
        )
    }
    /// ずらしたあとに四角を重ねると、必ず今の絵と同じになる（見つけ方を間違えても、絵は壊れない）
    #[test]
    fn shifting() {
        let (w, h) = (700, 500);
        let mut r = 1u64;
        let mut rnd = move || {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            r
        };
        let page: Vec<u8> = (0..w * 3000)
            .flat_map(|i| {
                let y = i / w;
                if y % 20 < 12 && i % w > 100 {
                    ((i as u64 * 2654435761) >> 13).to_le_bytes()[..4].to_vec()
                } else {
                    vec![250; 4]
                }
            })
            .collect();
        let view = |top: usize| {
            let mut p = page[top * w * 4..(top + h) * w * 4].to_vec();
            for y in 0..60 {
                for x in 0..w * 4 {
                    p[y * w * 4 + x] = 40
                }
            }
            p
        };
        let mut d = Differ::new(w, h);
        let mut shown = view(500);
        d.step(&shown, 80);
        let mut top = 500i64;
        let mut hit = 0;
        for k in 0..60 {
            let m = (rnd() % 400) as i64 - 200;
            top = (top + m).clamp(0, 2400);
            let mut now = view(top as usize);
            if k % 3 == 0 {
                let i = (rnd() % (w * h) as u64) as usize * 4;
                now[i] ^= 77
            }
            let s = d.shift(&now);
            for s in &s {
                let c = shown.clone();
                for i in 0..s.h as usize {
                    for x in s.x as usize * 4..(s.x + s.w) as usize * 4 {
                        shown[(s.to as usize + i) * w * 4 + x] =
                            c[(s.from as usize + i) * w * 4 + x]
                    }
                }
            }
            assert_eq!(shown, d.old);
            let t = d.step(&now, 80);
            let area: usize = t.iter().map(|t| t.w as usize * t.h as usize).sum();
            for t in &t {
                for y in t.y as usize..(t.y + t.h) as usize {
                    let (a, b) = (
                        (y * w + t.x as usize) * 4,
                        (y * w + (t.x + t.w) as usize) * 4,
                    );
                    shown[a..b].copy_from_slice(&now[a..b])
                }
            }
            assert_eq!(shown, now);
            if m.abs() > 1 && !s.is_empty() && area < w * h * 3 / 4 {
                hit += 1
            }
        }
        assert!(hit > 45, "{hit}")
    }
    /// 狭い回線では粗くなり、止まれば必ず全部が仕上がる
    #[test]
    fn fits() {
        let (w, h) = (640, 400);
        let mut r = 5u64;
        let mut noise = || {
            (0..w * h)
                .flat_map(|_| {
                    r ^= r << 13;
                    r ^= r >> 7;
                    r ^= r << 17;
                    r.to_le_bytes()[..4].to_vec()
                })
                .collect::<Vec<u8>>()
        };
        let mut d = Differ::new(w, h);
        let mut p = noise();
        for _ in 0..6 {
            d.fit(&p, 75, 20_000);
            p = noise()
        }
        let (t, more) = d.fit(&p, 75, 20_000);
        let n: usize = t.iter().map(|t| t.jpg.len()).sum();
        assert!(n < 30_000 && more, "{n}");
        let mut k = 0;
        loop {
            let (t, more) = d.fit(&p, 75, 20_000);
            let n: usize = t.iter().map(|t| t.jpg.len()).sum();
            assert!(n < 40_000 && !t.is_empty(), "{n}");
            k += 1;
            if !more {
                break;
            }
            assert!(k < 60)
        }
        assert!(d.fit(&p, 75, 20_000).0.is_empty() && k > 3);
        let t = Instant::now();
        let at = |s: f64| t + Duration::from_secs_f64(s);
        let run = |line: f64, sec: f64| {
            let mut p = Pace::default();
            let mut q: std::collections::VecDeque<(u32, f64)> = Default::default();
            let (mut now, mut end, mut i) = (0.0f64, 0.0f64, 0u32);
            while now < sec {
                while let Some(&(k, e)) = q.front() {
                    if e > now {
                        break;
                    }
                    p.done(k, at(e));
                    p.shown(k, at(e));
                    q.pop_front();
                }
                if p.free() {
                    i += 1;
                    let n = (p.rate * 0.7 / 60.0) as usize;
                    end = end.max(now) + n as f64 / line;
                    p.fly += n;
                    p.top = i;
                    p.sent.push_back((i, n, at(now)));
                    q.push_back((i, end + 0.04))
                }
                now += 1.0 / 60.0
            }
            p.rate
        }; // 線の太さ line（バイト/秒）をまねて、見積もりが近くに落ち着くか
           // 途中で往復の時間が変わる線（Wi-Fi から携帯へ移ったときなど）。10 秒で変わり、しばらくで元の速さに戻る。遅れも溜めない
        for l in [300e3, 2.5e6] {
            for (d0, d1) in [
                (0.008, 0.110),
                (0.008, 0.070),
                (0.040, 0.160),
                (0.150, 0.020),
            ] {
                let mut p = Pace::default();
                let mut q: std::collections::VecDeque<(u32, f64)> = Default::default();
                let (mut now, mut end, mut i, mut last, mut sent, mut worst) =
                    (0.0f64, 0.0f64, 0u32, 0.0f64, 0.0, 0.0f64);
                while now < 120.0 {
                    while let Some(&(k, e)) = q.front() {
                        if e > now {
                            break;
                        }
                        p.done(k, at(e));
                        p.shown(k, at(e));
                        q.pop_front();
                    }
                    if p.free() {
                        i += 1;
                        let n = (p.rate * 0.7 / 60.0) as usize;
                        end = end.max(now) + n as f64 / l;
                        if now > 25.0 {
                            sent += n as f64;
                            worst = worst.max(end - now)
                        }
                        p.sent(i, n, at(now));
                        last = last.max(end + if now < 10.0 { d0 } else { d1 });
                        q.push_back((i, last))
                    }
                    now += 1.0 / 60.0
                }
                assert!(
                    (l * 0.5..l * 3.5).contains(&p.rate) && sent / 95.0 > l * 0.5 && worst < 0.25,
                    "往復 {d0}→{d1} 線 {l}: 見積もり {:.0} 送れた {:.0} 遅れ {worst:.2}",
                    p.rate,
                    sent / 95.0
                );
                if std::env::var_os("TSU_SHOW").is_some() {
                    println!(
                        "往復 {d0}→{d1} 線 {l}: 見積もり {:.1} 倍・送れた {:.2}・遅れ {worst:.2}",
                        p.rate / l,
                        sent / 95.0 / l
                    )
                }
            }
        }
        // まとめて届く線（20 ミリ秒の刻み）でも、何倍にも見積もらず、遅れを溜めない
        for l in [600e3, 2.5e6] {
            let mut p = Pace::default();
            let mut q: std::collections::VecDeque<(u32, f64)> = Default::default();
            let (mut now, mut end, mut i, mut top, mut worst) =
                (0.0f64, 0.0f64, 0u32, 0.0f64, 0.0f64);
            while now < 20.0 {
                while let Some(&(k, e)) = q.front() {
                    if e > now {
                        break;
                    }
                    p.done(k, at(e));
                    p.shown(k, at(e));
                    q.pop_front();
                }
                if now > 3.0 {
                    top = top.max(p.rate);
                    worst = worst.max(end - now)
                }
                if p.free() {
                    i += 1;
                    let n = (p.rate * 0.7 / 60.0) as usize;
                    end = end.max(now) + n as f64 / l;
                    p.sent(i, n, at(now));
                    q.push_back((i, ((end + 0.02) / 0.02).ceil() * 0.02))
                }
                now += 1.0 / 60.0
            }
            assert!(top < l * 2.5 && worst < 0.2, "まとめて {l} {top} {worst}")
        }
        for l in [120e3, 600e3, 2.5e6] {
            let r = run(l, 20.0);
            assert!((l * 0.6..l * 2.2).contains(&r), "{l} {r}")
        }
    }
    #[test]
    fn differ() {
        let (w, h) = (200, 130);
        let mut d = Differ::new(w, h);
        let mut p = vec![30; w * h * 4];
        assert_eq!(
            d.step(&p, 80)
                .iter()
                .map(|t| t.w as usize * t.h as usize)
                .sum::<usize>(),
            w * h
        );
        assert!(d.step(&p, 80).is_empty());
        p[(129 * w + 199) * 4] = 9;
        let t = d.step(&p, 80);
        assert_eq!(
            (t.len(), t[0].x, t[0].y, t[0].w, t[0].h),
            (1, 192, 128, 8, 2)
        )
    }
}
