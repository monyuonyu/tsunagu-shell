//! Linux の音の係（PipeWire・PulseAudio）と、決まりのとおりに直接話す。鳴っている音を取る・音を鳴らす、の 2 つだけ
use std::{
    io::{Error, ErrorKind, Read, Result, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicI64, Ordering::*},
        mpsc::{sync_channel, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
const NONE: u32 = u32::MAX;
const VER: u32 = 12;
struct Tags(Vec<u8>);
impl Tags {
    pub(crate) fn new(cmd: u32, tag: u32) -> Self {
        Tags(vec![]).n(cmd).n(tag)
    }
    fn n(mut self, v: u32) -> Self {
        self.0.push(b'L');
        self.0.extend(v.to_be_bytes());
        self
    }
    fn s(mut self, v: &str) -> Self {
        self.0.push(b't');
        self.0.extend(v.as_bytes());
        self.0.push(0);
        self
    }
    fn no(mut self) -> Self {
        self.0.push(b'N');
        self
    }
    fn b(mut self, v: bool) -> Self {
        self.0.push(if v { b'1' } else { b'0' });
        self
    }
    /// 16 ビット・左右 2 つ・48000 回と、その並び
    fn form(mut self) -> Self {
        self.0.extend([b'a', 3, 2]);
        self.0.extend(48000u32.to_be_bytes());
        self.0.extend([b'm', 2, 1, 2]);
        self
    }
    fn vol(mut self) -> Self {
        self.0.extend([b'v', 2]);
        for _ in 0..2 {
            self.0.extend(0x10000u32.to_be_bytes())
        }
        self
    }
}
struct Pulse {
    s: UnixStream,
    b: Vec<u8>,
}
fn send(mut s: &UnixStream, ch: u32, d: &[u8]) -> Result<()> {
    let mut h = [0; 20];
    h[..4].copy_from_slice(&(d.len() as u32).to_be_bytes());
    h[4..8].copy_from_slice(&ch.to_be_bytes());
    s.write_all(&[&h[..], d].concat())
}
fn num(d: &[u8], i: usize) -> Option<u32> {
    let d = d.get(i * 5..i * 5 + 5)?;
    (d[0] == b'L').then(|| u32::from_be_bytes([d[1], d[2], d[3], d[4]]))
}
impl Pulse {
    pub(crate) fn new(name: &str) -> Result<Pulse> {
        let at = std::env::var("PULSE_SERVER")
            .ok()
            .map(|v| v.trim_start_matches("unix:").to_owned())
            .filter(|v| v.starts_with('/'))
            .map(PathBuf::from)
            .or_else(|| {
                Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("pulse/native"))
            })
            .ok_or_else(|| Error::other("音の係の場所が分かりません"))?;
        let s = UnixStream::connect(&at).map_err(|e| {
            Error::other(format!(
                "音の係（PipeWire・PulseAudio）がいません: {} {e}",
                at.display()
            ))
        })?;
        let mut p = Pulse { s, b: vec![] };
        let mut k = std::fs::read(
            std::env::var_os("PULSE_COOKIE")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                        .join(".config/pulse/cookie")
                }),
        )
        .unwrap_or_default();
        k.resize(256, 0);
        let mut a = Tags::new(8, 0).n(VER);
        a.0.push(b'x');
        a.0.extend(256u32.to_be_bytes());
        a.0.extend(k);
        p.ask(a)?;
        p.ask(Tags::new(9, 1).s(name))?;
        Ok(p)
    }
    /// 1 つ届くまで（時間内に来なければ None）。(線の番号, 中身)
    fn next(&mut self, t: Duration) -> Result<Option<(u32, Vec<u8>)>> {
        let end = Instant::now() + t;
        loop {
            if self.b.len() >= 20 {
                let n = u32::from_be_bytes(self.b[..4].try_into().unwrap()) as usize;
                if n > 1 << 24 {
                    return Err(ErrorKind::InvalidData.into());
                }
                if self.b.len() >= 20 + n {
                    let c = u32::from_be_bytes(self.b[4..8].try_into().unwrap());
                    let d = self.b[20..20 + n].to_vec();
                    self.b.drain(..20 + n);
                    return Ok(Some((c, d)));
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.s
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
            let mut k = [0; 16384];
            match self.s.read(&mut k) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.b.extend_from_slice(&k[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(None)
                }
                Err(e) => return Err(e),
            }
        }
    }
    /// 頼んで、返事の中身（番号 2 つの後ろ）をもらう
    fn ask(&mut self, t: Tags) -> Result<Vec<u8>> {
        let tag = num(&t.0, 1);
        send(&self.s, NONE, &t.0)?;
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if let Some((NONE, d)) = self.next(Duration::from_secs(5))? {
                if num(&d, 1) == tag {
                    return if num(&d, 0) == Some(2) {
                        Ok(d[10..].to_vec())
                    } else {
                        Err(Error::other(format!(
                            "音の係に断られました（{}）",
                            num(&d, 2).unwrap_or(0)
                        )))
                    };
                }
            }
        }
        Err(ErrorKind::TimedOut.into())
    }
}
/// from（出口の名前.monitor。空なら、いまの出口）で鳴っている音を、左右の順の 16 ビットで渡し続ける。f が偽を返すか end で終わる
pub fn record(from: &str, end: &AtomicBool, f: &mut dyn FnMut(&[i16]) -> bool) -> Result<()> {
    let mut p = Pulse::new("tsh")?;
    let mut t = Tags::new(5, 2)
        .s("画面の遠隔操作")
        .form()
        .n(NONE)
        .s(if from.is_empty() {
            "@DEFAULT_MONITOR@"
        } else {
            from
        })
        .n(1 << 18)
        .b(false)
        .n(1920);
    for _ in 0..7 {
        t = t.b(false)
    }
    p.ask(t)?;
    while !end.load(SeqCst) {
        match p.next(Duration::from_millis(200))? {
            Some((NONE, d)) => {
                if num(&d, 0) == Some(65) {
                    return Err(Error::other("音の取り出しが止められました"));
                }
            }
            Some((_, d)) => {
                let v: Vec<i16> = d
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                if !f(&v) {
                    return Ok(());
                }
            }
            None => (),
        }
    }
    Ok(())
}
/// 鳴らす係。溜めるのは約 60 ミリ秒。それより溜まったら捨てて追いつく
pub struct Player(SyncSender<Vec<i16>>);
impl Player {
    pub fn new(to: Option<&str>) -> Result<Player> {
        let mut p = Pulse::new("tsh")?;
        let mut t = Tags::new(3, 2).s("相手の画面の音").form().n(NONE);
        t = match to {
            Some(x) => t.s(x),
            None => t.no(),
        };
        const MS: u32 = 192;
        t = t
            .n(MS * 400)
            .b(false)
            .n(MS * 60)
            .n(MS * 40)
            .n(MS * 10)
            .n(0)
            .vol();
        for _ in 0..7 {
            t = t.b(false)
        }
        let r = p.ask(t)?;
        let (ch, first) = (
            num(&r, 0).ok_or(ErrorKind::InvalidData)?,
            num(&r, 2).unwrap_or(0),
        );
        let room = Arc::new(AtomicI64::new(first as i64));
        let (tx, rx) = sync_channel::<Vec<i16>>(32);
        let w = p.s.try_clone()?;
        let r2 = room.clone();
        let dead = Arc::new(AtomicBool::new(false));
        let d2 = dead.clone();
        std::thread::spawn(move || {
            while !d2.load(SeqCst) {
                match p.next(Duration::from_millis(500)) {
                    Ok(Some((NONE, d))) => match num(&d, 0) {
                        Some(61) => {
                            r2.fetch_add(num(&d, 3).unwrap_or(0) as i64, SeqCst);
                        }
                        Some(64) => d2.store(true, SeqCst),
                        _ => (),
                    },
                    Ok(_) => (),
                    Err(_) => d2.store(true, SeqCst),
                }
            }
        });
        std::thread::spawn(move || {
            for v in rx {
                if dead.load(SeqCst) {
                    return;
                }
                let n = v.len() as i64 * 2;
                if room.load(SeqCst) < -(MS as i64 * 50) {
                    continue;
                }
                room.fetch_sub(n, SeqCst);
                if send(
                    &w,
                    ch,
                    &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(),
                )
                .is_err()
                {
                    return;
                }
            }
            dead.store(true, SeqCst);
            let _ = w.shutdown(std::net::Shutdown::Both);
        });
        Ok(Player(tx))
    }
    /// 鳴らす。係がいなくなっていたら偽
    pub fn play(&self, v: Vec<i16>) -> bool {
        !matches!(
            self.0.try_send(v),
            Err(std::sync::mpsc::TrySendError::Disconnected(_))
        )
    }
}
