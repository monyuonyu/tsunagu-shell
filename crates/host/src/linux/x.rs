//! X の決まりで画面の係と話すための土台（窓を出す側はこれを使う: shell の x11.rs と、下の QR の窓）
use std::{
    collections::VecDeque,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::{Duration, Instant},
};
type E = Box<dyn std::error::Error>;
pub fn w2(v: usize) -> [u8; 2] {
    (v as u16).to_le_bytes()
}
pub fn g2(d: &[u8], i: usize) -> usize {
    u16::from_le_bytes([d[i], d[i + 1]]) as usize
}
pub fn g4(d: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]])
}
pub fn pad(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0)
    }
}
/// 1 つの頼み。長さは自分で入れる
///（64 KB 語を超える物は、長い頼みの形で。始めに BIG-REQUESTS を入れておく）
pub fn ask(op: u8, b: u8, w: &[u32], tail: &[u8]) -> Vec<u8> {
    if tail.len() > 200_000 {
        let mut v = vec![op, b, 0, 0];
        for x in std::iter::once(&(((8 + w.len() * 4 + tail.len()).div_ceil(4)) as u32)).chain(w) {
            v.extend_from_slice(&x.to_le_bytes())
        }
        v.extend_from_slice(tail);
        pad(&mut v);
        return v;
    }
    let mut v = vec![op, b, 0, 0];
    for x in w {
        v.extend_from_slice(&x.to_le_bytes())
    }
    v.extend_from_slice(tail);
    pad(&mut v);
    let n = w2(v.len() / 4);
    v[2..4].copy_from_slice(&n);
    v
}
pub struct Ear {
    pub s: UnixStream,
    pub b: Vec<u8>,
}
impl Ear {
    /// 1 つの知らせ。時間内に来なければ None
    pub fn next(&mut self, t: Duration) -> std::io::Result<Option<Vec<u8>>> {
        let end = Instant::now() + t;
        loop {
            if self.b.len() >= 32 {
                let n = 32
                    + if matches!(self.b[0] & 127, 1 | 35) {
                        g4(&self.b, 4) as usize * 4
                    } else {
                        0
                    };
                if self.b.len() >= n {
                    return Ok(Some(self.b.drain(..n).collect()));
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.s
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
            let mut k = [0; 65536];
            match self.s.read(&mut k) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.b.extend_from_slice(&k[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(None)
                }
                Err(e) => return Err(e),
            }
        }
    }
    pub fn reply(&mut self, later: &mut VecDeque<Vec<u8>>) -> Result<Vec<u8>, E> {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) {
            match self.next(Duration::from_secs(5))? {
                Some(m) if m[0] == 1 => return Ok(m),
                Some(m) if m[0] == 0 => return Err("画面の係に断られました".into()),
                Some(m) => later.push_back(m),
                None => (),
            }
        }
        Err("画面の係から返事がありません".into())
    }
}
/// 画面の係の合言葉（.Xauthority）
pub fn cookie(n: &str) -> Vec<u8> {
    let p = std::env::var_os("XAUTHORITY")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".Xauthority")
        });
    let d = std::fs::read(p).unwrap_or_default();
    let mut i = 0;
    let mut any = vec![];
    let take = |i: &mut usize| -> Option<Vec<u8>> {
        let n = (*d.get(*i)? as usize) << 8 | *d.get(*i + 1)? as usize;
        *i += 2 + n;
        d.get(*i - n..*i).map(|x| x.to_vec())
    };
    while i + 2 <= d.len() {
        i += 2;
        let (Some(_), Some(no), Some(k), Some(v)) =
            (take(&mut i), take(&mut i), take(&mut i), take(&mut i))
        else {
            break;
        };
        if k == b"MIT-MAGIC-COOKIE-1" {
            if no == n.as_bytes() {
                return v;
            }
            any = v
        }
    }
    any
}
pub fn seat() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty())
}
pub fn link() -> Result<(UnixStream, Vec<u8>), E> {
    let d = std::env::var("DISPLAY")?;
    let n = d
        .rsplit_once(':')
        .ok_or("DISPLAY が変です")?
        .1
        .split('.')
        .next()
        .unwrap_or("0")
        .to_owned();
    let mut s = UnixStream::connect(format!("/tmp/.X11-unix/X{n}"))
        .map_err(|e| format!("この机に窓を出せません（{e}）"))?;
    let c = cookie(&n);
    let k: &[u8] = if c.is_empty() {
        b""
    } else {
        b"MIT-MAGIC-COOKIE-1"
    };
    let mut m = vec![b'l', 0, 11, 0, 0, 0];
    m.extend(w2(k.len()));
    m.extend(w2(c.len()));
    m.extend([0, 0]);
    m.extend(k);
    pad(&mut m);
    m.extend(&c);
    pad(&mut m);
    s.write_all(&m)?;
    let mut h = [0; 8];
    s.read_exact(&mut h)?;
    let mut b = vec![0; g2(&h, 6) * 4];
    s.read_exact(&mut b)?;
    if h[0] != 1 {
        return Err(format!(
            "この机に窓を出せません（{}）",
            String::from_utf8_lossy(&b[..(h[1] as usize).min(b.len())]).trim()
        )
        .into());
    }
    Ok((s, b))
}
/// 24 ビットの色で窓を作るための見え方の番号。机の色数が違っても（30 ビットなど）、たいていは一緒に用意されている。scr は、画面の説明の始まり
pub fn true_color(b: &[u8], scr: usize) -> Option<u32> {
    if b[scr + 38] == 24 {
        return Some(g4(b, scr + 32));
    }
    let mut i = scr + 40;
    for _ in 0..b[scr + 39] {
        let n = g2(b, i + 2);
        for v in b.get(i + 8..i + 8 + n * 24)?.chunks(24) {
            if b[i] == 24 && v[4] == 4 && [8, 12, 16].map(|k| g4(v, k)) == [0xff_0000, 0xff00, 0xff]
            {
                return Some(g4(v, 0));
            }
        }
        i += 8 + n * 24
    }
    None
}
/// 24 ビットの窓を 1 つ作る頼み（色の表も付ける。map はその番号）
pub fn window(
    win: u32,
    map: u32,
    root: u32,
    visual: u32,
    at: [usize; 4],
    bg: u32,
    events: u32,
) -> Vec<u8> {
    let mut m = vec![];
    for v in at.into_iter().chain([0, 1]) {
        m.extend(w2(v))
    }
    for v in [visual, 0x280a, bg, 0, events, map] {
        m.extend(v.to_le_bytes())
    }
    [
        ask(78, 0, &[map, root, visual], &[]),
        ask(1, 24, &[win, root], &m),
    ]
    .concat()
}
/// 白黒のます目（QR）の窓を出し、閉じられるか、時間が来るまで待つ
pub fn squares(q: &[Vec<bool>], title: &str, life: Duration) -> Result<(), E> {
    let (x, b) = link()?;
    let mut ear = Ear {
        s: x.try_clone()?,
        b: vec![],
    };
    let mut later = VecDeque::new();
    let (base, vn) = (g4(&b, 4), g2(&b, 16));
    let scr = 32 + vn.div_ceil(4) * 4 + b[21] as usize * 8;
    let (root, sw, sh, depth) = (g4(&b, scr), g2(&b, scr + 20), g2(&b, scr + 22), b[scr + 38]);
    let mut o = x;
    let n = q.len();
    let k = (sh * 6 / 10 / (n + 8)).clamp(3, 14);
    let side = (n + 8) * k;
    let mut a = [0; 4];
    for (i, t) in [
        "WM_PROTOCOLS",
        "WM_DELETE_WINDOW",
        "_NET_WM_NAME",
        "UTF8_STRING",
    ]
    .iter()
    .enumerate()
    {
        o.write_all(&ask(16, 0, &[t.len() as u32], t.as_bytes()))?;
        a[i] = g4(&ear.reply(&mut later)?, 8)
    }
    let (win, white, black) = (base, base + 1, base + 2);
    let mut m = vec![];
    for v in [
        sw.saturating_sub(side) / 2,
        sh.saturating_sub(side) / 2,
        side,
        side,
        0,
        1,
    ] {
        m.extend(w2(v))
    }
    for v in [0u32, 0x802, 0xff_ffff, 0x2_8001] {
        m.extend(v.to_le_bytes())
    }
    o.write_all(&ask(1, depth, &[win, root], &m))?;
    o.write_all(&ask(55, 0, &[white, win, 4, 0xff_ffff], &[]))?;
    o.write_all(&ask(55, 0, &[black, win, 4, 0], &[]))?;
    o.write_all(&ask(18, 0, &[win, a[0], 4, 32, 1], &a[1].to_le_bytes()))?;
    o.write_all(&ask(
        18,
        0,
        &[win, a[2], a[3], 8, title.len() as u32],
        title.as_bytes(),
    ))?;
    o.write_all(&ask(18, 0, &[win, 67, 31, 8, 16], b"tsunagu\0tsunagu\0"))?;
    // 大きさは変えさせない
    let mut hint = vec![0u8; 72];
    hint[0] = 0x30;
    for (i, v) in [(20, side), (24, side), (28, side), (32, side)] {
        hint[i..i + 4].copy_from_slice(&(v as u32).to_le_bytes())
    }
    o.write_all(&ask(18, 0, &[win, 40, 41, 32, 18], &hint))?;
    o.write_all(&ask(8, 0, &[win], &[]))?;
    let draw: Vec<u8> = q
        .iter()
        .enumerate()
        .flat_map(|(y, r)| {
            r.iter()
                .enumerate()
                .filter(|x| *x.1)
                .flat_map(move |(x, _)| [(x + 4) * k, (y + 4) * k, k, k].into_iter().flat_map(w2))
                .collect::<Vec<_>>()
        })
        .collect();
    let end = Instant::now() + life;
    while Instant::now() < end {
        let e = match later.pop_front() {
            Some(e) => e,
            None => match ear.next(Duration::from_millis(500))? {
                Some(e) => e,
                None => continue,
            },
        };
        match e[0] & 127 {
            12 => {
                o.write_all(&ask(
                    70,
                    0,
                    &[win, white],
                    &[0, 0, side, side]
                        .into_iter()
                        .flat_map(w2)
                        .collect::<Vec<_>>(),
                ))?;
                for c in draw.chunks(8 * 4000) {
                    o.write_all(&ask(70, 0, &[win, black], c))?
                }
            }
            33 if g4(&e, 12) == a[1] => return Ok(()),
            17 => return Ok(()),
            _ => (),
        }
    }
    Ok(())
}
/// 先に届いていて、まだ見ていない知らせ
pub type Later = std::collections::VecDeque<Vec<u8>>;
/// 名前を番号に替える
pub fn atoms<const N: usize>(
    o: &mut UnixStream,
    ear: &mut Ear,
    later: &mut Later,
    names: &[&str; N],
) -> Result<[u32; N], E> {
    let mut a = [0; N];
    for (a, n) in a.iter_mut().zip(names) {
        o.write_all(&ask(16, 0, &[n.len() as u32], n.as_bytes()))?;
        *a = g4(&ear.reply(later)?, 8)
    }
    Ok(a)
}
/// 鍵盤の並び。何番のキーの、何段目の字か（b は、つないだときの最初の返事）
pub struct Keys {
    min: u8,
    v: Vec<u8>,
}
impl Keys {
    pub fn ask(o: &mut UnixStream, ear: &mut Ear, later: &mut Later, b: &[u8]) -> Result<Keys, E> {
        let (min, max) = (b[26], b[27]);
        let mut q = ask(101, 0, &[min as u32 | (max - min + 1) as u32 * 256], &[]);
        q.truncate(8);
        o.write_all(&q)?;
        let v = ear.reply(later)?;
        Ok(Keys { min, v })
    }
    pub fn sym(&self, c: u8, i: usize) -> u32 {
        let n = self.v[1] as usize;
        let p = 32 + (c.saturating_sub(self.min) as usize * n + i) * 4;
        if c >= self.min && i < n && p + 4 <= self.v.len() {
            g4(&self.v, p)
        } else {
            0
        }
    }
    /// 「@」がそのまま打てる＝日本語の並び
    pub fn jp(&self) -> bool {
        (32..self.v.len().saturating_sub(3))
            .step_by((self.v[1] as usize).max(1) * 4)
            .any(|i| g4(&self.v, i) == 0x40)
    }
}
