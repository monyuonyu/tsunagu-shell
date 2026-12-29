//! 試験用（Linux）: 動く絵を見せ、受け取った操作を 1 行ずつ書く
use crate::{desk::Got, Spot};
use std::sync::Arc;
use tsunagu_net::{place, In, Pane, ALL, MAIN};
/// 標準の出力と、TSU_LOG のファイル（別の物から起こされて、出力を取られるとき用）に書く
macro_rules! note { ($($x:tt)*) => { write_down(&format!($($x)*)) } }
fn write_down(s: &str) {
    use std::io::Write;
    println!("{s}");
    if let Some(p) = std::env::var_os("TSU_LOG") {
        let f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p);
        let _ = f.and_then(|mut f| f.write_all(format!("{s}\n").as_bytes()));
    }
}
pub fn clip_image(p: &[u8]) -> bool {
    let Some((w, h, _)) = tsunagu_net::png::decode(p) else {
        return false;
    };
    note!("画像 {w}x{h}");
    *CB.lock().unwrap() = Some(Cb::P(p.to_vec()));
    true
}
enum Cb {
    P(Vec<u8>),
    T(String),
    F(Vec<std::path::PathBuf>),
}
static CB: std::sync::Mutex<Option<Cb>> = std::sync::Mutex::new(None);
pub fn clip_text(t: &str) -> u8 {
    note!("クリップボード {t:?}");
    *CB.lock().unwrap() = Some(Cb::T(t.into()));
    2
}
pub fn clip_files(v: &[std::path::PathBuf]) -> bool {
    note!("ファイル {v:?}");
    *CB.lock().unwrap() = Some(Cb::F(v.to_vec()));
    true
}
pub fn clip_take(_: bool) -> Got {
    match &*CB.lock().unwrap() {
        Some(Cb::T(t)) => Got::Text(t.clone()),
        Some(Cb::F(v)) => Got::Files(v.clone()),
        Some(Cb::P(p)) => Got::Image(p.clone()),
        None => Got::No,
    }
}
pub fn as_user<T>(f: impl FnOnce() -> T) -> Option<T> {
    Some(f())
}
pub fn inbox() -> Option<std::path::PathBuf> {
    std::env::var_os("TSU_IN").map(Into::into)
}
pub fn zone(_: i64) -> i64 {
    0
}
pub fn init() {}
pub fn give(k: &str) {
    note!("{k}")
}
pub fn ask() -> Option<String> {
    std::env::var("TSU_KEY").ok()
}
pub fn fence() -> u32 {
    4
}
pub fn home() -> std::path::PathBuf {
    std::env::temp_dir().join("tsunagu-demo")
}
pub fn name() -> String {
    "試し".into()
}
pub fn notice(m: &str) {
    note!("知らせ {m}")
}
pub fn status(m: &str) {
    note!("状態 {m}")
}
pub fn confirm(m: &str, ok: impl Fn() -> bool) -> Option<bool> {
    if std::env::var_os("TSU_MUTE").is_some() {
        return None;
    }
    let n: u32 = std::env::var("TSU_WAIT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    for _ in 0..n * 10 {
        if !ok() {
            note!("離れた");
            return Some(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(100))
    }
    let y = std::env::var_os("TSU_NO").is_none();
    note!("確認 {y} {}", m.replace('\n', ""));
    Some(y)
}
pub fn show_code(c: &str, u: &str) -> bool {
    let m = crate::qr::make(format!("{u}#{c}").as_bytes());
    note!("{c} {}", m.map_or(0, |m| m.len()));
    false
}
pub fn run() -> ! {
    loop {
        std::thread::park()
    }
}
#[derive(Default)]
pub struct Held(Arc<Spot>);
impl Held {
    pub fn with(s: Arc<Spot>) -> Self {
        let mut h = Held::default();
        h.0 = s;
        h
    }
    pub fn apply(&mut self, i: In) {
        note!("操作 {i:?}");
        match i {
            In::Move(x, y) => *AT.lock().unwrap() = (x, y),
            In::Free => *self = Held::with(self.0.clone()),
            In::Pick(k) => self.0.want.store(k, std::sync::atomic::Ordering::SeqCst),
            In::Wheel(_, y) => {
                OFF.fetch_add(y as i32, std::sync::atomic::Ordering::SeqCst);
            }
            _ => (),
        }
    }
}
static OFF: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static AT: std::sync::Mutex<(u16, u16)> = std::sync::Mutex::new((500, 300));
pub struct Pointer((u16, u16), bool);
impl Pointer {
    pub const HAVE: bool = true;
    pub fn new(_: Arc<Spot>) -> Self {
        Pointer((0, 0), false)
    }
    pub fn poll(&mut self) -> Vec<Vec<u8>> {
        let mut v = vec![];
        if !self.1 {
            self.1 = true;
            v.push(tsunagu_net::arrow(&tsunagu_net::Arrow {
                hx: 2,
                hy: 3,
                w: 12,
                h: 20,
                px: [255, 0, 0, 255].repeat(240),
            }))
        }
        let a = *AT.lock().unwrap();
        if a != self.0 {
            self.0 = a;
            v.push(tsunagu_net::cursor(a.0 as i32, a.1 as i32, true))
        }
        v
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        note!("離した")
    }
}
/// 用意した音（ADTS のファイル）を、本当の速さで繰り返す
pub fn sound(
    end: &std::sync::atomic::AtomicBool,
    aac: bool,
    _: bool,
    mut out: impl FnMut(u8, Vec<u8>) -> bool,
) {
    note!("音 始め");
    if !aac {
        let mut w = tsunagu_net::wave::Wave::default();
        let t = std::time::Instant::now();
        let mut i = 0u32;
        while !end.load(std::sync::atomic::Ordering::SeqCst) {
            while t.elapsed().as_secs_f64() < i as f64 / 48000.0 {
                std::thread::sleep(std::time::Duration::from_millis(2))
            }
            let v: Vec<i16> = (i..i + 960)
                .flat_map(|k| {
                    let s = ((k as f64 / 48000.0 * 440.0 * std::f64::consts::TAU).sin() * 9000.0)
                        as i16;
                    [s, s]
                })
                .collect();
            i += 960;
            if !w.put(&v, &mut |p| out(13, p)) {
                break;
            }
        }
        note!("音 終わり");
        return;
    }
    let d = std::env::var_os("TSU_SOUND")
        .and_then(|f| std::fs::read(f).ok())
        .unwrap_or_default();
    let mut v = vec![];
    let mut i = 0;
    while i + 7 < d.len() {
        let n = (d[i + 3] as usize & 3) << 11 | (d[i + 4] as usize) << 3 | d[i + 5] as usize >> 5;
        v.push(d[i + 7..(i + n).min(d.len())].to_vec());
        i += n.max(7)
    }
    let t = std::time::Instant::now();
    for (k, f) in v.iter().cycle().enumerate() {
        while t.elapsed().as_secs_f64() < k as f64 * 1024.0 / 48000.0 {
            std::thread::sleep(std::time::Duration::from_millis(2))
        }
        if end.load(std::sync::atomic::Ordering::SeqCst) || !out(12, f.clone()) {
            break;
        }
    }
    note!("音 終わり")
}
/// 画面が何枚かあるふり（TSU_SCREENS のファイルに枚数。途中で変えられる）
fn many() -> Vec<Pane> {
    let n: u32 = std::env::var_os("TSU_SCREENS")
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(1);
    let mut x = 0;
    (0..n)
        .map(|k| {
            let (w, h) = (1000 - 200 * k, 600 - 100 * k);
            let p = Pane {
                x,
                y: 0,
                w,
                h,
                main: k == 0,
            };
            x += w as i32;
            p
        })
        .collect()
}
pub struct Screen {
    pick: u8,
    now: u8,
    list: Vec<Pane>,
    out: Vec<u8>,
    px: Vec<u8>,
    n: usize,
    wh: (usize, usize),
    film: Option<(
        std::process::Child,
        std::sync::mpsc::Receiver<Vec<u8>>,
        (usize, usize, u32),
        u32,
        bool,
    )>,
}
const W: usize = 1000;
const H: usize = 600;
impl Screen {
    pub fn why(&self) -> String {
        String::new()
    }
    pub fn new(_: Arc<Spot>) -> Self {
        let mut px = vec![0; W * H * 4];
        for y in 0..H {
            for x in 0..W {
                let i = (y * W + x) * 4;
                px[i] = (x / 4) as u8;
                px[i + 1] = (y / 3) as u8;
                px[i + 2] = 90
            }
        }
        Screen {
            pick: MAIN,
            now: 0,
            list: vec![],
            out: vec![],
            px,
            n: 0,
            wh: (W, H),
            film: None,
        }
    }
    pub fn peek(&mut self, d: bool, _: u32) -> Option<(usize, usize, Option<f32>)> {
        let (mut w, mut h, _) = self.grab(d)?;
        self.list = many();
        self.now = place(self.pick, &self.list).0;
        if self.list.len() > 1 {
            if self.now != ALL {
                let p = &self.list[self.now as usize];
                let (a, b) = (p.w as usize, p.h as usize);
                self.out.clear();
                for y in 0..b {
                    self.out.extend_from_slice(&self.px[y * w * 4..][..a * 4])
                }
                (w, h) = (a, b)
            } else {
                self.out.clone_from(&self.px)
            }
            let c = match self.now {
                0 => [255, 255, 255],
                1 => [0, 255, 255],
                ALL => [255, 255, 0],
                _ => [255, 0, 255],
            };
            for y in 20..60 {
                for x in 20..60 {
                    self.out[(y * w + x) * 4..][..3].copy_from_slice(&c)
                }
            }
        } else {
            self.out.clear()
        }
        self.wh = (w, h);
        Some((
            w,
            h,
            std::env::var_os("TSU_STOP")
                .is_some_and(|f| std::path::Path::new(&f).exists())
                .then_some(0.0),
        ))
    }
    pub fn pixels(&mut self) -> Option<&[u8]> {
        Some(if self.out.is_empty() {
            &self.px
        } else {
            &self.out
        })
    }
    pub fn screens(&self) -> (u8, Vec<Pane>) {
        (self.now, self.list.clone())
    }
    pub fn choose(&mut self, k: u8) -> bool {
        let new = k != self.pick;
        self.pick = k;
        new
    }
    /// 動画の回路のかわりに ffmpeg（H.264）。頼らない絵がほしいときは起こし直す
    pub fn films(&self) -> u8 {
        if std::env::var_os("TSU_FILM").is_some() {
            8
        } else {
            0
        }
    }
    pub fn film_stop(&mut self) {
        if let Some(mut f) = self.film.take() {
            let _ = f.0.kill();
            let _ = f.0.wait();
        }
    }
    pub fn film_ready(&mut self) -> bool {
        self.film.is_some()
    }
    pub fn film_start(&mut self, _: u8, p: (usize, usize, u32), rate: u32) {
        use std::{io::Read, process::*};
        self.film_stop();
        note!("動画 {}x{} {} 枚 {rate}", p.0, p.1, p.2);
        let mut c = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-probesize",
                "32",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "bgr0",
                "-s",
                &format!("{}x{}", self.wh.0, self.wh.1),
                "-r",
                "60",
                "-i",
                "-",
                "-vf",
                &format!(
                    "scale={}:{}:flags=fast_bilinear:out_color_matrix=bt709",
                    p.0, p.1
                ),
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-g",
                "99999",
                "-b:v",
                &rate.to_string(),
                "-maxrate",
                &rate.to_string(),
                "-bufsize",
                &(rate / 20).to_string(),
                "-flush_packets",
                "1",
                "-f",
                "h264",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut o = c.stdout.take().unwrap();
        let (s, r) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut b = vec![0; 1 << 20];
            while let Ok(n @ 1..) = o.read(&mut b) {
                if s.send(b[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        self.film = Some((c, r, p, rate, true))
    }
    pub fn film(&mut self, r: u32, key: bool) -> Option<(Vec<u8>, bool, bool)> {
        use std::io::Write;
        let now = self.film.as_ref()?.3;
        self.n += 1;
        if key && !self.film.as_ref()?.4 || self.n % 40 == 0 && (r > now / 2 * 3 || r < now / 3 * 2)
        {
            let p = self.film.as_ref()?.2;
            self.film_start(8, p, r)
        }
        let f = self.film.as_mut()?;
        f.0.stdin
            .as_mut()?
            .write_all(if self.out.is_empty() {
                &self.px
            } else {
                &self.out
            })
            .ok()?;
        let mut v = f.1.recv_timeout(std::time::Duration::from_secs(2)).ok()?;
        while let Ok(m) = f.1.recv_timeout(std::time::Duration::from_millis(4)) {
            v.extend(m)
        }
        if std::env::var_os("TSU_FILM").is_some_and(|x| x == "bad") {
            v.iter_mut().skip(5).for_each(|b| *b ^= 0x5a)
        }
        Some((v, false, std::mem::take(&mut f.4)))
    }
    pub fn grab(&mut self, _: bool) -> Option<(usize, usize, &[u8])> {
        self.n += 1;
        if let Some(r) = std::env::var_os("TSU_RAW") {
            // 録った絵（1920×1200 の BGRX の列）を 1 秒 30 枚で流し、左上に今の時刻（10 ミリ秒の単位で 16 桁の白黒）を入れる
            use std::io::{Read, Seek};
            const N: usize = 1920 * 1200 * 4;
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64;
            let mut f = std::fs::File::open(r).unwrap();
            let k = f.metadata().unwrap().len() / N as u64;
            let stop =
                std::env::var_os("TSU_STOP").is_some_and(|f| std::path::Path::new(&f).exists());
            let i = if stop { 0 } else { ms * 30 / 1000 % (2 * k) };
            f.seek(std::io::SeekFrom::Start(i.min(2 * k - 1 - i) * N as u64))
                .unwrap();
            self.px.resize(N, 0);
            f.read_exact(&mut self.px).unwrap();
            if !stop {
                for b in 0..16 {
                    let v = if ms / 10 >> b & 1 == 1 { 255 } else { 0 };
                    for y in 0..64 {
                        let i = (y * 1920 + b * 64) * 4;
                        self.px[i..i + 256].fill(v)
                    }
                }
            }
            return Some((1920, 1200, &self.px));
        }
        if std::env::var_os("TSU_LOCK").is_some_and(|f| std::path::Path::new(&f).exists()) {
            return None;
        }
        let c = if self.n / 15 % 2 == 0 {
            [0, 0, 255]
        } else {
            [0, 255, 0]
        };
        let off = OFF.load(std::sync::atomic::Ordering::SeqCst);
        if off != 0 {
            for y in 170..H {
                for x in 0..W {
                    let (a, b) = ((y as i32 + off + 100_000) as u32 / 8, x as u32 / 8);
                    let v = (a.wrapping_mul(2_654_435) ^ b.wrapping_mul(40_503)) >> 5 & 255;
                    self.px[(y * W + x) * 4..][..3].fill(v as u8)
                }
            }
        }
        for y in 100..160 {
            for x in 100..160 {
                self.px[(y * W + x) * 4..][..3].copy_from_slice(&c)
            }
        }
        Some((W, H, &self.px))
    }
}

pub fn brisk(_: bool) {}
