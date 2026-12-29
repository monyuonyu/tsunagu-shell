//! Windows: 電源が入ったときから、サインインの前でも使えるように、3 つに分けて動かす
//!   親（--boss、SYSTEM）: ほかの 2 つを起こし、どちらかが終わったら両方を起こし直す。通信はしない
//!   受付（--front、LOCAL SERVICE から権限をさらに削る）: 外との通信・暗号・登録の確認。画面には触れない
//!   手と目（--hands、SYSTEM。画面のある席）: 画面の取り込みと操作だけ。外とは話さない
//! 受付と手と目は、親が作った名前の無い管（標準入出力）だけでつながる。ほかのプログラムは入り込めない
//! 1 通＝長さ 4 ‖ 種類 1 ‖ 線の番号 1 ‖ 中身。 受付→: 1 始める 2 終わる 3 絵をくれ（きれいさ・できること・送ってよい量・やり直すか） 4 操作 5 いまの様子 6 はい・いいえを聞く 7 知らせ 8 クリップボードの頼み（相手から来た 1 通のまま）　→受付: 3 絵（0 暗い／1・幅・高さ・絵） 6 答え 8 クリップボードの返事と、矢印・音・画面の一覧（そのまま相手へ）
use crate::os;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    os::windows::io::FromRawHandle,
    path::Path,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicU8, Ordering::*},
        mpsc::{channel, sync_channel, Receiver, Sender, SyncSender},
        Mutex, OnceLock,
    },
    time::Duration,
};
use tsunagu_net::{book::log, *};
type H = isize;
const MAXM: usize = 48 << 20;
fn status_file() -> std::path::PathBuf {
    os::status_dir().unwrap_or_default().join("status.txt")
}
const STOP: &str = r"Global\tsunagu-stop";
#[repr(C)]
struct Si {
    cb: u32,
    a: [usize; 3],
    b: [u32; 8],
    sw: u16,
    r2: u16,
    r: usize,
    h: [H; 3],
}
#[repr(C)]
struct Pi {
    p: H,
    t: H,
    pid: u32,
    tid: u32,
}
#[repr(C)]
struct Sa {
    n: u32,
    sd: *mut u8,
    inh: i32,
}
#[link(name = "kernel32")]
extern "system" {
    fn GetStdHandle(n: u32) -> H;
    fn CreatePipe(r: *mut H, w: *mut H, a: *const Sa, n: u32) -> i32;
    fn SetHandleInformation(h: H, m: u32, f: u32) -> i32;
    fn CloseHandle(h: H) -> i32;
    fn GetCurrentProcess() -> H;
    fn WTSGetActiveConsoleSessionId() -> u32;
    fn WaitForMultipleObjects(n: u32, h: *const H, all: i32, t: u32) -> u32;
    fn CreateJobObjectW(a: H, n: H) -> H;
    fn AssignProcessToJobObject(j: H, p: H) -> i32;
    fn SetInformationJobObject(j: H, k: i32, p: *const u8, n: u32) -> i32;
    fn TerminateJobObject(j: H, c: u32) -> i32;
    fn ResumeThread(t: H) -> u32;
    fn TerminateProcess(p: H, c: u32) -> i32;
    fn CreateEventW(a: *const Sa, m: i32, s: i32, n: *const u16) -> H;
    fn OpenEventW(a: u32, i: i32, n: *const u16) -> H;
    fn SetEvent(h: H) -> i32;
    fn LocalFree(p: *mut u8) -> H;
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(p: H, a: u32, t: *mut H) -> i32;
    fn DuplicateTokenEx(t: H, a: u32, s: *const Sa, l: i32, k: i32, o: *mut H) -> i32;
    fn SetTokenInformation(t: H, k: i32, p: *const u32, n: u32) -> i32;
    fn LogonUserW(u: *const u16, d: *const u16, p: *const u16, k: u32, v: u32, t: *mut H) -> i32;
    fn CreateRestrictedToken(
        t: H,
        f: u32,
        a: u32,
        b: *const u8,
        c: u32,
        d: *const u8,
        e: u32,
        g: *const u8,
        n: *mut H,
    ) -> i32;
    fn CreateProcessAsUserW(
        t: H,
        n: *const u16,
        c: *mut u16,
        a: H,
        b: H,
        i: i32,
        f: u32,
        e: H,
        d: *const u16,
        s: *const Si,
        p: *mut Pi,
    ) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        s: *const u16,
        r: u32,
        o: *mut *mut u8,
        n: *mut u32,
    ) -> i32;
}
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn ck(r: i32) -> io::Result<()> {
    if r == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn put(o: &Mutex<File>, k: u8, id: u8, d: &[&[u8]]) -> bool {
    let n: usize = d.iter().map(|x| x.len()).sum();
    let mut b = Vec::with_capacity(n + 6);
    b.extend_from_slice(&(n as u32 + 2).to_le_bytes());
    b.extend_from_slice(&[k, id]);
    for x in d {
        b.extend_from_slice(x)
    }
    o.lock().is_ok_and(|mut f| f.write_all(&b).is_ok())
}
fn get(f: &mut File) -> Option<Vec<u8>> {
    let mut n = [0; 4];
    f.read_exact(&mut n).ok()?;
    let n = u32::from_le_bytes(n) as usize;
    if !(2..=MAXM).contains(&n) {
        return None;
    }
    let mut b = vec![0; n];
    f.read_exact(&mut b).ok()?;
    Some(b)
}
fn stdio() -> (File, File) {
    unsafe {
        (
            File::from_raw_handle(GetStdHandle(-10i32 as u32) as _),
            File::from_raw_handle(GetStdHandle(-11i32 as u32) as _),
        )
    }
}

// ── 受付の側
struct Link {
    out: Mutex<File>,
    to: Mutex<HashMap<(u8, u8), Sender<Vec<u8>>>>,
}
static LINK: OnceLock<Link> = OnceLock::new();
pub fn split() -> bool {
    LINK.get().is_some()
}
/// 手と目への管をつなぐ。切れたら受付も終わる（親が両方を起こし直す）
pub fn join() {
    let (mut i, o) = stdio();
    let _ = LINK.set(Link {
        out: Mutex::new(o),
        to: Mutex::default(),
    });
    std::thread::spawn(move || {
        while let Some(m) = get(&mut i) {
            if let Some(s) = LINK.get().unwrap().to.lock().unwrap().get(&(m[0], m[1])) {
                let _ = s.send(m[2..].to_vec());
            }
        }
        std::process::exit(3)
    });
}
fn wait(l: &Link, k: u8, id: u8) -> Receiver<Vec<u8>> {
    let (s, r) = channel();
    l.to.lock().unwrap().insert((k, id), s);
    r
}
pub fn status(m: &str) {
    match LINK.get() {
        Some(l) => {
            put(&l.out, 5, 0, &[m.as_bytes()]);
        }
        None => os::status(m),
    }
}
pub fn notice(m: &str) {
    match LINK.get() {
        Some(l) => {
            put(&l.out, 7, 0, &[m.as_bytes()]);
        }
        None => os::notice(m),
    }
}
pub fn confirm(m: &str, ok: impl Fn() -> bool + Send + 'static) -> Option<bool> {
    let Some(l) = LINK.get() else {
        return os::confirm(m, ok);
    };
    let r = wait(l, 6, 0);
    if !put(&l.out, 6, 0, &[m.as_bytes()]) {
        return None;
    }
    match r.recv_timeout(Duration::from_secs(178)) {
        Ok(v) if v == [1] => Some(true),
        Ok(v) if v == [0] => Some(false),
        _ => None,
    }
}
/// 見ている線 1 本分の目と手
pub enum Eye {
    Here(crate::Look),
    Far(u8, Receiver<Vec<u8>>, bool),
}
pub enum Hand {
    Here(os::Held),
    Far(u8),
}
pub enum Desk {
    Here(SyncSender<In>),
    Far(u8),
}
impl Desk {
    pub fn ask(&self, raw: &[u8], i: In) {
        match self {
            Desk::Here(s) => {
                let _ = s.send(i);
            }
            Desk::Far(id) => {
                if let Some(l) = LINK.get() {
                    put(&l.out, 8, *id, &[raw]);
                }
            }
        }
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        if let (Desk::Far(id), Some(l)) = (&*self, LINK.get()) {
            l.to.lock().unwrap().remove(&(8, *id));
        }
    }
}
fn desk(say: Sender<Vec<u8>>) -> SyncSender<In> {
    let (s, r) = sync_channel(64);
    std::thread::spawn(move || crate::desk::work(r, |m| say.send(m).is_ok()));
    s
}
pub fn open(say: Sender<Vec<u8>>) -> (Eye, Hand, Desk) {
    let Some(l) = LINK.get() else {
        let (s2, spot) = (say.clone(), std::sync::Arc::new(crate::Spot::default()));
        return (
            Eye::Here(crate::Look::new(move |m| s2.send(m).is_ok(), spot.clone())),
            Hand::Here(os::Held::with(spot)),
            Desk::Here(desk(say)),
        );
    };
    static N: AtomicU8 = AtomicU8::new(0);
    let id = N.fetch_add(1, SeqCst);
    let r = wait(l, 3, id);
    l.to.lock().unwrap().insert((8, id), say);
    put(&l.out, 1, id, &[]);
    (Eye::Far(id, r, false), Hand::Far(id), Desk::Far(id))
}
impl Eye {
    pub fn why(&self) -> String {
        match self {
            Eye::Here(l) => l.why(),
            Eye::Far(..) => String::new(),
        }
    }
    pub fn look(
        &mut self,
        q: u8,
        can: u8,
        room: usize,
        again: bool,
    ) -> Option<(u16, u16, Vec<u8>)> {
        match self {
            Eye::Here(l) => l.look(q, can, room, again),
            Eye::Far(id, r, ahead) => {
                let l = LINK.get()?;
                let ask = || {
                    put(
                        &l.out,
                        3,
                        *id,
                        &[&[q, can], &(room as u32).to_le_bytes(), &[again as u8]],
                    )
                };
                if !std::mem::take(ahead) && !ask() {
                    return None;
                }
                let v = r.recv_timeout(Duration::from_secs(10)).ok()?;
                if v.get(5) == Some(&11) {
                    *ahead = ask()
                } // 動画の間は、送っているあいだに次の 1 枚を作らせておく
                if v.len() < 10 || v[0] != 1 {
                    return None;
                }
                Some((
                    u16::from_le_bytes([v[1], v[2]]),
                    u16::from_le_bytes([v[3], v[4]]),
                    v[5..].to_vec(),
                ))
            }
        }
    }
}
impl Drop for Eye {
    fn drop(&mut self) {
        if let (Eye::Far(id, ..), Some(l)) = (&*self, LINK.get()) {
            l.to.lock().unwrap().remove(&(3, *id));
            put(&l.out, 2, *id, &[]);
        }
    }
}
impl Hand {
    /// raw は、相手から来た 1 通のまま（手の側でもう一度確かめる）
    pub fn apply(&mut self, raw: &[u8], i: In) {
        match self {
            Hand::Here(h) => h.apply(i),
            Hand::Far(id) => {
                if let Some(l) = LINK.get() {
                    put(&l.out, 4, *id, &[raw]);
                }
            }
        }
    }
}

// ── 手と目の側（SYSTEM）。受付が乗っ取られても、できるのは画面を見て操作することだけ
pub fn hands() -> ! {
    os::init();
    os::fence();
    let (mut i, o) = stdio();
    let out: &'static Mutex<File> = Box::leak(Box::new(Mutex::new(o)));
    let mut v: HashMap<u8, (os::Held, Sender<(u8, u8, usize, bool)>, SyncSender<In>)> =
        HashMap::new();
    say("待っています");
    while let Some(m) = get(&mut i) {
        let (id, d) = (m[1], &m[2..]);
        match m[0] {
            1 if v.len() < 8 => {
                let (s, r) = channel::<(u8, u8, usize, bool)>();
                let (ds, dr) = sync_channel(64);
                std::thread::spawn(move || crate::desk::work(dr, |m| put(out, 8, id, &[&m])));
                let spot = std::sync::Arc::new(crate::Spot::default());
                v.insert(id, (os::Held::with(spot.clone()), s, ds));
                std::thread::spawn(move || {
                    let mut l = crate::Look::new(move |m| put(out, 8, id, &[&m]), spot);
                    for (q, can, room, again) in r {
                        let ok = match l.look(q, can, room, again) {
                            Some((w, h, f)) => {
                                put(out, 3, id, &[&[1], &w.to_le_bytes(), &h.to_le_bytes(), &f])
                            }
                            None => put(out, 3, id, &[&[0]]),
                        };
                        if !ok {
                            break;
                        }
                    }
                });
            }
            2 => {
                os::follow(true);
                v.remove(&id);
            }
            3 => {
                if let (Some(x), Some(q)) = (v.get(&id), d.first()) {
                    let _ = x.1.send((
                        (*q).clamp(10, 95),
                        d.get(1).copied().unwrap_or(0),
                        d.get(2..6).map_or(1 << 20, |b| {
                            u32::from_le_bytes(b.try_into().unwrap()) as usize
                        }),
                        d.get(6) == Some(&1),
                    ));
                }
            }
            4 => {
                if let (Some(x), Some(e)) = (v.get_mut(&id), parse(d)) {
                    os::follow(false);
                    x.0.apply(e)
                }
            }
            8 => {
                if let (Some(x), Some(e)) = (v.get(&id), parse(d)) {
                    let _ = x.2.send(e);
                }
            }
            5 => say(&String::from_utf8_lossy(d)),
            6 => {
                let t: String = String::from_utf8_lossy(d).chars().take(600).collect();
                std::thread::spawn(move || {
                    let t0 = std::time::Instant::now();
                    let y = if os::at_desk() {
                        os::confirm(&t, move || {
                            t0.elapsed() < Duration::from_secs(175) && os::at_desk()
                        })
                    } else {
                        None
                    };
                    put(out, 6, 0, &[&[y.map_or(2, |y| y as u8)]]);
                });
            }
            7 => {
                let t: String = String::from_utf8_lossy(d).chars().take(600).collect();
                if os::at_desk() {
                    std::thread::spawn(move || os::notice(&t));
                }
            }
            _ => (),
        }
    }
    os::follow(true);
    drop(v);
    std::process::exit(0) // 管が切れた。押したままの物を離して終わる
}
/// 見ている人がいるかを、サインインした人の印（--tray）が読めるように書いておく
fn say(m: &str) {
    let _ = std::fs::write(status_file(), m);
}
/// サインインした人の印。いまの様子を映し、押すと全部の線を切れる
pub fn tray() -> ! {
    std::thread::spawn(|| {
        let mut was = String::new();
        loop {
            let s =
                std::fs::read_to_string(status_file()).unwrap_or_else(|_| "止まっています".into());
            if s != was {
                os::status(&s);
                was = s
            }
            std::thread::sleep(Duration::from_secs(1))
        }
    });
    os::run()
}
pub fn stop() -> bool {
    unsafe {
        let h = OpenEventW(2, 0, w(STOP).as_ptr());
        let ok = h != 0 && SetEvent(h) != 0;
        if h != 0 {
            CloseHandle(h);
        }
        ok
    }
}

// ── 親
/// i・o は、起こす相手の標準入出力になる管。渡したら、こちらの分は閉じる
fn start(t: &Own, args: &str, desk: &str, i: Own, o: Own, job: Option<&Cage>) -> io::Result<Kid> {
    unsafe {
        let exe = std::env::current_exe()?;
        let mut c = w(&format!(
            "\"{}\" {}{args}",
            exe.display(),
            crate::PRE.get().unwrap_or(&"")
        ));
        let mut d = w(desk);
        let mut s: Si = std::mem::zeroed();
        s.cb = size_of::<Si>() as u32;
        s.a[1] = d.as_mut_ptr() as usize;
        s.b[7] = 0x100;
        s.h = [i.0, o.0, 0];
        let mut p: Pi = std::mem::zeroed();
        for h in [&i, &o] {
            ck(SetHandleInformation(h.0, 1, 1))?
        }
        let r = ck(CreateProcessAsUserW(
            t.0,
            w(&exe.display().to_string()).as_ptr(),
            c.as_mut_ptr(),
            0,
            0,
            1,
            0x0800_0004,
            0,
            null(),
            &s,
            &mut p,
        ));
        for h in [&i, &o] {
            SetHandleInformation(h.0, 1, 0);
        }
        r?;
        let kid = Kid(p.p);
        if let Some(j) = job {
            if AssignProcessToJobObject(j.0, p.p) == 0 {
                let e = io::Error::last_os_error();
                CloseHandle(p.t);
                return Err(e);
            }
        }
        ResumeThread(p.t);
        CloseHandle(p.t);
        Ok(kid)
    }
}
/// 持っている間だけ開いている口（管・しるし）
struct Own(H);
impl Drop for Own {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { CloseHandle(self.0) };
        }
    }
}
/// 起こしたプログラム。捨てると終わらせる
struct Kid(H);
impl Drop for Kid {
    fn drop(&mut self) {
        unsafe {
            TerminateProcess(self.0, 0);
            CloseHandle(self.0);
        }
    }
}
/// 親が終われば「手と目」も終わる囲い。受付は入れられない（断られる）が、手と目が終われば管が切れて自分で終わる
struct Cage(H);
impl Cage {
    pub(crate) fn new() -> io::Result<Cage> {
        unsafe {
            let j = Cage(CreateJobObjectW(0, 0));
            let mut lim = [0u8; 144];
            lim[16..20].copy_from_slice(&0x2000u32.to_le_bytes());
            ck(SetInformationJobObject(j.0, 9, lim.as_ptr(), 144))?;
            Ok(j)
        }
    }
}
impl Drop for Cage {
    fn drop(&mut self) {
        unsafe {
            TerminateJobObject(self.0, 0);
            CloseHandle(self.0);
        }
    }
}
/// 戻りは、手と目が始まってすぐ終わったか
fn once(dir: &Path, listen: &str, stop: H, loose: bool) -> io::Result<bool> {
    unsafe {
        let seat = WTSGetActiveConsoleSessionId();
        if seat == u32::MAX {
            std::thread::sleep(Duration::from_secs(1));
            return Ok(false);
        }
        let pipe = |n: u32| {
            let (mut r, mut w) = (Own(0), Own(0));
            ck(CreatePipe(&mut r.0, &mut w.0, null(), n)).map(|_| (r, w))
        };
        let (to_hands, from_front) = pipe(1 << 16)?;
        let (to_front, from_hands) = pipe(1 << 20)?;
        let (mut me, mut sys, mut ls, mut low) = (Own(0), Own(0), Own(0), Own(0));
        ck(OpenProcessToken(GetCurrentProcess(), 0xf01ff, &mut me.0))?;
        ck(DuplicateTokenEx(me.0, 0xf01ff, null(), 2, 1, &mut sys.0))?;
        ck(SetTokenInformation(sys.0, 12, &seat, 4))?;
        ck(LogonUserW(
            w("LocalService").as_ptr(),
            w("NT AUTHORITY").as_ptr(),
            null(),
            5,
            0,
            &mut ls.0,
        ))?;
        ck(CreateRestrictedToken(
            ls.0,
            1,
            0,
            null(),
            0,
            null(),
            0,
            null(),
            &mut low.0,
        ))?;
        let cage = Cage::new()?;
        let h = start(
            &sys,
            if loose { "--hands --loose" } else { "--hands" },
            r"winsta0\default",
            to_hands,
            from_hands,
            Some(&cage),
        )?;
        let f = start(
            &low,
            &format!("--front --listen {listen} --data \"{}\"", dir.display()),
            "",
            to_front,
            from_front,
            None,
        )?;
        let t0 = std::time::Instant::now();
        log(dir, &format!("起こした 席 {seat}"));
        let why = loop {
            match WaitForMultipleObjects(3, [stop, h.0, f.0].as_ptr(), 0, 1000) {
                0 => break "「切る」が押された",
                1 => break "手と目が終わった",
                2 => break "受付が終わった",
                u32::MAX => return Err(io::Error::last_os_error()),
                _ => {
                    if WTSGetActiveConsoleSessionId() != seat {
                        break "使う席が変わった";
                    }
                }
            }
        };
        log(dir, why);
        // 受付を先に終わらせる。手と目は、管が切れたのを見て、押したままのキーを離してから終わる。それを少しだけ待つ
        drop(f);
        WaitForMultipleObjects(1, &h.0, 0, 1500);
        Ok(why == "手と目が終わった" && t0.elapsed() < Duration::from_secs(15))
    }
}
pub fn boss(dir: &Path, listen: &str) -> ! {
    let stop = unsafe {
        let mut sd = null_mut();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x100002;;;IU)").as_ptr(),
            1,
            &mut sd,
            null_mut(),
        );
        let h = CreateEventW(
            &Sa {
                n: size_of::<Sa>() as u32,
                sd,
                inh: 0,
            },
            0,
            0,
            w(STOP).as_ptr(),
        );
        LocalFree(sd);
        h
    }; // 画面の前の人だけが押せる「切る」
    let (mut fell, mut loose) = (0, false);
    loop {
        match once(dir, listen, stop, loose) {
            Ok(true) => {
                fell += 1;
                if fell >= 3 && !loose {
                    loose = true;
                    log(
                        dir,
                        "手と目が続けて落ちたので、GPU のドライバーと合わない囲いを 1 つ外す",
                    )
                }
                if fell > 6 {
                    std::thread::sleep(Duration::from_secs(20))
                }
            }
            Ok(false) => fell = 0,
            Err(e) => {
                log(dir, &format!("起こせない {e}"));
                std::thread::sleep(Duration::from_secs(10))
            }
        }
        std::thread::sleep(Duration::from_secs(1))
    }
}
