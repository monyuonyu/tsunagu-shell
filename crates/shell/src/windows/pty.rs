//! Windows で命令を動かす。命令は PowerShell に渡す（字は UTF-8、終わりの番号もそのまま）。端末は ConPTY（Windows 10 1809 から）
use std::{
    fs::File,
    io,
    os::windows::{
        io::{AsRawHandle, FromRawHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};
type H = isize;
#[link(name = "kernel32")]
extern "system" {
    fn CreateJobObjectW(a: H, n: H) -> H;
    fn AssignProcessToJobObject(j: H, p: H) -> i32;
    fn TerminateJobObject(j: H, c: u32) -> i32;
    fn CloseHandle(h: H) -> i32;
}
static JOBS: Mutex<Vec<(u32, H)>> = Mutex::new(Vec::new()); // 命令ごとの囲い。線が切れたら、その命令が起こした物も全部止める
pub fn size(t: &Term, c: u16, r: u16) {
    if let Ok(g) = t.0.lock() {
        if let Some(h) = *g {
            unsafe {
                ResizePseudoConsole(h, c as u32 | (r as u32) << 16);
            }
        }
    }
}
pub fn hangup(p: u32) {
    end(p)
}
pub fn end(p: u32) {
    for (_, j) in JOBS.lock().unwrap().iter().filter(|x| x.0 == p) {
        unsafe {
            TerminateJobObject(*j, 1);
        }
    }
}
pub fn done(p: u32) {
    JOBS.lock().unwrap().retain(|x| {
        if x.0 == p {
            unsafe {
                CloseHandle(x.1);
            }
        }
        x.0 != p
    })
}
// ── 端末（動かす側）
#[link(name = "kernel32")]
extern "system" {
    fn CreatePipe(r: *mut H, w: *mut H, a: H, n: u32) -> i32;
    fn InitializeProcThreadAttributeList(l: *mut u8, n: u32, f: u32, s: *mut usize) -> i32;
    fn UpdateProcThreadAttribute(l: *mut u8, f: u32, a: usize, v: H, n: usize, p: H, r: H) -> i32;
    fn DeleteProcThreadAttributeList(l: *mut u8);
    fn CreateProcessW(
        n: H,
        c: *mut u16,
        a: H,
        b: H,
        i: i32,
        f: u32,
        e: H,
        d: *const u16,
        s: *const Six,
        p: *mut Pi,
    ) -> i32;
    fn ResumeThread(t: H) -> u32;
    fn GetStdHandle(n: u32) -> H;
    fn GetConsoleMode(h: H, m: *mut u32) -> i32;
    fn SetConsoleMode(h: H, m: u32) -> i32;
    fn GetConsoleScreenBufferInfo(h: H, i: *mut [u16; 11]) -> i32;
    fn GetConsoleCP() -> u32;
    fn GetConsoleOutputCP() -> u32;
    fn SetConsoleCP(c: u32) -> i32;
    fn SetConsoleOutputCP(c: u32) -> i32;
}
tsunagu_host::late! { "kernel32.dll", 0x8000_4001_u32 as i32; fn CreatePseudoConsole(s: u32, i: H, o: H, f: u32, h: *mut H) -> i32; fn ResizePseudoConsole(h: H, s: u32) -> i32; }
tsunagu_host::late! { "kernel32.dll", (); fn ClosePseudoConsole(h: H) -> (); }
#[repr(C)]
struct Six {
    si: Si,
    l: *mut u8,
}
#[derive(Clone)]
pub struct Term(Arc<Mutex<Option<H>>>);
/// 端末で動いている 1 つ。終わったら端末をたたむ（たたむまで、出力の管は閉じない）
pub struct Kid {
    h: H,
    pid: u32,
    t: Term,
    end: Option<i32>,
}
unsafe impl Send for Kid {}
impl Kid {
    pub fn id(&self) -> u32 {
        self.pid
    }
    pub fn poll(&mut self) -> io::Result<Option<i32>> {
        if self.end.is_none() && unsafe { WaitForSingleObject(self.h, 0) } == 0 {
            let mut c = 0;
            unsafe {
                GetExitCodeProcess(self.h, &mut c);
            }
            self.end = Some(c as i32);
            self.fold()
        }
        Ok(self.end)
    }
    pub fn wait(&mut self) {
        unsafe {
            WaitForSingleObject(self.h, 5000);
        }
        let _ = self.poll();
        self.fold()
    }
    fn fold(&self) {
        if let Some(h) = self.t.0.lock().ok().and_then(|mut g| g.take()) {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(60));
                unsafe { ClosePseudoConsole(h) }
            });
        }
    }
}
impl Drop for Kid {
    fn drop(&mut self) {
        self.fold();
        unsafe {
            CloseHandle(self.h);
        }
    }
}
pub fn with_tty(cmd: &str, c: u16, r: u16) -> io::Result<(Kid, File, File, Term)> {
    unsafe {
        let ck = |r: i32| {
            if r == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        };
        let (mut ir, mut iw, mut or, mut ow) = (0, 0, 0, 0);
        ck(CreatePipe(&mut ir, &mut iw, 0, 0))?;
        ck(CreatePipe(&mut or, &mut ow, 0, 0))?;
        let (w, o) = (
            File::from_raw_handle(iw as _),
            File::from_raw_handle(or as _),
        );
        let mut con = 0;
        let e = CreatePseudoConsole(c as u32 | (r as u32) << 16, ir, ow, 0, &mut con);
        CloseHandle(ir);
        CloseHandle(ow);
        if e < 0 {
            return Err(io::Error::other(if e as u32 == 0x8000_4001 {
                "この Windows では、端末として入れません（Windows 10 1809 から）。命令は「tsh 名前 -- 命令」で動きます".into()
            } else {
                format!("端末を作れません {e:08x}")
            }));
        }
        let t = Term(Arc::new(Mutex::new(Some(con))));
        let mut n = 0;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut n);
        let mut l = vec![0u64; n / 8 + 1];
        let l = l.as_mut_ptr().cast::<u8>();
        let mut start = || -> io::Result<Pi> {
            ck(InitializeProcThreadAttributeList(l, 1, 0, &mut n))?;
            ck(UpdateProcThreadAttribute(l, 0, 0x20016, con, 8, 0, 0))?;
            let mut s: Six = std::mem::zeroed();
            s.si.cb = size_of::<Six>() as u32;
            s.si.b[7] = 0x100;
            s.l = l;
            let e = b64(&format!("$global:LASTEXITCODE=$null\n{cmd}{TAIL}")
                .encode_utf16()
                .flat_map(|c| c.to_le_bytes())
                .collect::<Vec<_>>());
            let mut c: Vec<u16> = if cmd.is_empty() {
                format!("\"{}\" -NoLogo", shell())
            } else {
                format!(
                    "\"{}\" -NoLogo -NoProfile -ExecutionPolicy Bypass -EncodedCommand {e}",
                    shell()
                )
            }
            .encode_utf16()
            .chain([0])
            .collect();
            if c.len() > 32000 {
                return Err(io::Error::other("命令が長すぎます"));
            }
            let d: Vec<u16> = std::env::var("USERPROFILE")
                .unwrap_or("C:\\".into())
                .encode_utf16()
                .chain([0])
                .collect();
            let mut p: Pi = std::mem::zeroed();
            let y = ck(CreateProcessW(
                0,
                c.as_mut_ptr(),
                0,
                0,
                0,
                0x0008_0004,
                0,
                d.as_ptr(),
                &s,
                &mut p,
            ));
            DeleteProcThreadAttributeList(l);
            y?;
            Ok(p)
        };
        let p = match start() {
            Ok(p) => p,
            Err(e) => {
                std::thread::spawn(move || ClosePseudoConsole(con));
                return Err(e);
            }
        };
        let j = CreateJobObjectW(0, 0);
        if j != 0 {
            AssignProcessToJobObject(j, p.p);
            JOBS.lock().unwrap().push((p.pid, j))
        }
        ResumeThread(p.t);
        CloseHandle(p.t);
        Ok((
            Kid {
                h: p.p,
                pid: p.pid,
                t: t.clone(),
                end: None,
            },
            o,
            w,
            t,
        ))
    }
}
// ── 端末（頼む側）。黒い窓を、打った物も出た物もそのまま通す形にする
fn con() -> Option<(H, H, u32, u32)> {
    unsafe {
        let (i, o) = (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32));
        let (mut a, mut b) = (0, 0);
        (GetConsoleMode(i, &mut a) != 0 && GetConsoleMode(o, &mut b) != 0).then_some((i, o, a, b))
    }
}
pub fn tty() -> bool {
    con().is_some()
}
pub fn window() -> (u16, u16) {
    con()
        .and_then(|(_, o, ..)| {
            let mut b = [0u16; 11];
            (unsafe { GetConsoleScreenBufferInfo(o, &mut b) } != 0).then(|| {
                (
                    (b[7] as i16 - b[5] as i16 + 1).max(2) as u16,
                    (b[8] as i16 - b[6] as i16 + 1).max(2) as u16,
                )
            })
        })
        .unwrap_or((80, 24))
}
pub struct Raw((H, H, u32, u32), u32, u32);
impl Raw {
    pub fn new() -> Option<Raw> {
        let c = con()?;
        unsafe {
            let r = Raw(c, GetConsoleCP(), GetConsoleOutputCP());
            SetConsoleCP(65001);
            SetConsoleOutputCP(65001);
            // 出口: 制御の字を読む 1・行末で折り返す 2・色などの合図を読む 4・改行で頭に戻さない 8
            (SetConsoleMode(c.0, 0x200) != 0 && SetConsoleMode(c.1, 0xf) != 0).then_some(r)
        }
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        unsafe {
            SetConsoleMode(self.0 .0, self.0 .2);
            SetConsoleMode(self.0 .1, self.0 .3);
            SetConsoleCP(self.1);
            SetConsoleOutputCP(self.2);
        }
    }
}
/// Windows に付いてくる PowerShell の場所（PATH に同じ名前の別の物があっても、こちらを使う）
fn shell() -> String {
    let p = format!(
        r"{}\System32\WindowsPowerShell\v1.0\powershell.exe",
        std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into())
    );
    if std::path::Path::new(&p).exists() {
        p
    } else {
        "powershell.exe".into()
    }
}
/// この黒い窓を使っているのが自分だけなら、離れる（窓のアプリとして開いたとき。古い Windows では、マニフェストの指定が効かない）
pub fn alone() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(p: *mut u32, n: u32) -> u32;
    }
    let mut v = [0; 4];
    if unsafe { GetConsoleProcessList(v.as_mut_ptr(), 4) } == 1 {
        lone()
    }
}
fn b64(d: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in d.chunks(3) {
        let v = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() {
                A[(v >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            })
        }
    }
    o
}
/// 命令の後始末。最後の exe の番号。0 でも、そのあとの命令が失敗していれば 1（exe の「2>&1」だけで $? が偽になる分は除く）
const TAIL: &str = "\n$k=$?;if($LASTEXITCODE){exit $LASTEXITCODE};if(!$k -and !($LASTEXITCODE -eq 0 -and $Error.Count -and $Error[0].FullyQualifiedErrorId -like 'NativeCommandError*')){exit 1};exit 0";
/// 端末でない命令。空なら、標準入力の中身をそのまま命令として動かす
pub fn plain(cmd: &str) -> io::Result<Child> {
    let q: String = cmd
        .chars()
        .flat_map(|c| {
            std::iter::repeat_n(
                c,
                if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
                    2
                } else {
                    1
                },
            )
        })
        .collect(); // PowerShell は、曲がった引用符も ' と同じに読む
    let pipe = if cmd.to_lowercase().contains("$input") {
        "$input|"
    } else {
        ""
    };
    // 命令の解釈は、字の設定のあとで（先に全部を読ませると、書き間違いの知らせが XML と Shift_JIS で返る）
    let s = format!("$ProgressPreference='SilentlyContinue';$u=New-Object Text.UTF8Encoding $false;[Console]::OutputEncoding=$u;$OutputEncoding=$u;$global:LASTEXITCODE=$null;$s={};try{{$s=[scriptblock]::Create($s+@'\n{TAIL}\n'@)}}catch{{$x=$_.Exception;if($x.InnerException){{$x=$x.InnerException}};[Console]::Error.WriteLine($x.Message);exit 1}}\n{}. $s", if cmd.is_empty() { "(New-Object IO.StreamReader([Console]::OpenStandardInput(),$u)).ReadToEnd()".into() } else { format!("'{q}'") }, pipe);
    let e = b64(s.as_bytes());
    if e.len() > 32000 {
        return Err(io::Error::other(
            "命令が長すぎます。ファイルにして写してから動かしてください",
        ));
    }
    // 中身は環境変数で渡し、すぐ消す（-EncodedCommand だと、PowerShell がエラーを XML で出す）
    let mut c = Command::new(shell());
    c.args(["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &format!("$t=$env:TSH_RUN;Remove-Item Env:TSH_RUN;$t=[scriptblock]::Create([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($t)));{pipe}. $t")]).env("TSH_RUN", &e).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(0x08000000);
    if let Some(h) = std::env::var_os("USERPROFILE") {
        c.current_dir(h);
    }
    let p = c.spawn()?;
    let j = unsafe { CreateJobObjectW(0, 0) };
    if j != 0 {
        unsafe {
            AssignProcessToJobObject(j, p.as_raw_handle() as H);
        }
        JOBS.lock().unwrap().push((p.id(), j))
    }
    Ok(p)
}
/// 親と切り離して起こす。タスクの係の囲いから出られないとき（--limited など）は、親と一緒に止まる形で起こす
pub fn apart(c: &mut Command) -> io::Result<Child> {
    const HIDDEN: u32 = 0x0800_0000;
    const OUTSIDE: u32 = 0x0100_0000;
    c.creation_flags(HIDDEN | OUTSIDE)
        .spawn()
        .or_else(|_| c.creation_flags(HIDDEN).spawn())
}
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
    sid: *const u8,
    attr: u32,
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(p: H, a: u32, t: *mut H) -> i32;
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
    fn SetTokenInformation(t: H, k: i32, p: *const u8, n: u32) -> i32;
    fn GetTokenInformation(t: H, k: i32, p: *mut u8, n: u32, r: *mut u32) -> i32;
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
    fn InitializeAcl(a: *mut u8, n: u32, r: u32) -> i32;
    fn AddAccessAllowedAce(a: *mut u8, r: u32, m: u32, s: *const u8) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> H;
    fn WaitForSingleObject(h: H, t: u32) -> u32;
    fn GetExitCodeProcess(h: H, c: *mut u32) -> i32;
    fn SetInformationJobObject(j: H, k: i32, p: *const u8, n: u32) -> i32;
}
/// 管理者の権限で起こされていたら、それを捨てた自分を起こし直す（親は待つだけ）。捨てられなければ始めない
pub fn humble() -> io::Result<()> {
    unsafe {
        let ck = |r: i32| {
            if r == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        };
        let mut t = 0;
        ck(OpenProcessToken(GetCurrentProcess(), 0x8b, &mut t))?;
        let mut e = 0u32;
        let mut n = 0;
        ck(GetTokenInformation(t, 20, (&raw mut e).cast(), 4, &mut n))?;
        if e == 0 {
            return Ok(());
        }
        if std::env::args().any(|a| a == "--humbled") {
            return Err(io::Error::other("管理者の権限を捨てられませんでした"));
        }
        let mut r = 0;
        ck(CreateRestrictedToken(
            t,
            4,
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            &mut r,
        ))?;
        let sid: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 16, 0, 0x20, 0, 0];
        ck(SetTokenInformation(
            r,
            25,
            (&raw const *&Sa {
                sid: sid.as_ptr(),
                attr: 0x20,
            })
                .cast(),
            16 + 12,
        ))?; // 管理者の組を外し、信頼の高さを「中」に
        let mut u = [0u64; 32];
        ck(GetTokenInformation(
            t,
            1,
            u.as_mut_ptr().cast(),
            256,
            &mut n,
        ))?;
        let me = u[0] as *const u8;
        ck(SetTokenInformation(r, 4, (&raw const me).cast(), 8))?;
        let mut acl = [0u32; 64];
        ck(InitializeAcl(acl.as_mut_ptr().cast(), 256, 2))?;
        let sys: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
        for s in [me, sys.as_ptr()] {
            ck(AddAccessAllowedAce(
                acl.as_mut_ptr().cast(),
                2,
                0x1000_0000,
                s,
            ))?
        }
        let a = acl.as_ptr();
        ck(SetTokenInformation(r, 6, (&raw const a).cast(), 8))?; // 作る物の持ち主と許しは本人に
        let mut c: Vec<u16> = std::env::args()
            .enumerate()
            .map(|(i, a)| {
                if i == 0 || a.is_empty() || a.contains([' ', '\t']) {
                    format!("\"{a}\"")
                } else {
                    a
                }
            })
            .chain(["--humbled".into()])
            .collect::<Vec<_>>()
            .join(" ")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut si: Si = std::mem::zeroed();
        si.cb = size_of::<Si>() as u32;
        let mut pi: Pi = std::mem::zeroed();
        let j = CreateJobObjectW(0, 0);
        let mut lim = [0u8; 144];
        lim[16..20].copy_from_slice(&0x2800u32.to_le_bytes());
        SetInformationJobObject(j, 9, lim.as_ptr(), 144);
        ck(CreateProcessAsUserW(
            r,
            std::ptr::null(),
            c.as_mut_ptr(),
            0,
            0,
            0,
            0x0800_0000,
            0,
            std::ptr::null(),
            &si,
            &mut pi,
        ))?;
        AssignProcessToJobObject(j, pi.p);
        WaitForSingleObject(pi.p, u32::MAX);
        let mut k = 1;
        GetExitCodeProcess(pi.p, &mut k);
        std::process::exit(k as i32)
    }
} // 親が止まれば子も止まる
/// 黒い窓から離れる（標準入出力が管なら、そのまま使える）
pub fn lone() {
    #[link(name = "kernel32")]
    extern "system" {
        fn FreeConsole() -> i32;
    }
    unsafe {
        FreeConsole();
    }
}
