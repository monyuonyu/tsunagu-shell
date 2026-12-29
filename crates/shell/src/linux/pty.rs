//! 端末（pty）を作って、いつものシェルを動かす。C の口はここだけ
use std::{
    fs::File,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
};
#[repr(C)]
struct Ws {
    r: u16,
    c: u16,
    x: u16,
    y: u16,
}
extern "C" {
    fn posix_openpt(f: i32) -> i32;
    fn grantpt(f: i32) -> i32;
    fn unlockpt(f: i32) -> i32;
    fn ptsname_r(f: i32, b: *mut u8, n: usize) -> i32;
    fn ioctl(f: i32, r: u64, ...) -> i32;
    fn setsid() -> i32;
    fn kill(p: i32, s: i32) -> i32;
    fn isatty(f: i32) -> i32;
    fn fcntl(f: i32, c: i32, ...) -> i32;
}
fn ck(r: i32) -> io::Result<i32> {
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(r)
    }
}
pub fn size(f: &File, c: u16, r: u16) {
    unsafe {
        ioctl(f.as_raw_fd(), 0x5414, &Ws { r, c, x: 0, y: 0 });
    }
}
pub fn tty() -> bool {
    unsafe { isatty(0) == 1 && isatty(1) == 1 }
}
pub fn window() -> (u16, u16) {
    let mut w = Ws {
        r: 24,
        c: 80,
        x: 0,
        y: 0,
    };
    unsafe {
        ioctl(1, 0x5413, &mut w);
    }
    if w.c == 0 {
        (80, 24)
    } else {
        (w.c, w.r)
    }
}
/// 線が切れたら、その端末で動いていた物の全部に「切れた」と知らせる
pub fn hangup(p: u32) {
    unsafe {
        kill(-(p as i32), 1);
        kill(-(p as i32), 18);
    }
}
pub fn done(_: u32) {}
pub fn end(p: u32) {
    unsafe {
        kill(-(p as i32), 9);
    }
}
fn base(cmd: &str) -> Command {
    let sh = std::env::var("SHELL").unwrap_or("/bin/sh".into());
    let mut c = Command::new(&sh);
    if cmd.is_empty() {
        c.arg("-l");
    } else {
        c.args(["-c", cmd]);
    }
    if let Some(h) = std::env::var_os("HOME") {
        c.current_dir(h);
    }
    for k in [
        "INVOCATION_ID",
        "JOURNAL_STREAM",
        "LISTEN_FDS",
        "NOTIFY_SOCKET",
        "SYSTEMD_EXEC_PID",
        "MEMORY_PRESSURE_WATCH",
        "MEMORY_PRESSURE_WRITE",
    ] {
        c.env_remove(k);
    }
    c
}
pub fn with_tty(cmd: &str, c: u16, r: u16) -> io::Result<(Kid, File, File, Term)> {
    unsafe {
        let m = File::from(OwnedFd::from_raw_fd(ck(posix_openpt(0x80102))?));
        ck(grantpt(m.as_raw_fd()))?;
        ck(unlockpt(m.as_raw_fd()))?;
        let mut b = [0u8; 128];
        if ptsname_r(m.as_raw_fd(), b.as_mut_ptr(), 128) != 0 {
            return Err(io::Error::last_os_error());
        }
        let n = b.iter().position(|x| *x == 0).unwrap_or(0);
        let name = std::str::from_utf8(&b[..n]).map_err(io::Error::other)?;
        ck(fcntl(m.as_raw_fd(), 2, 1))?;
        let s = {
            use std::os::unix::fs::OpenOptionsExt;
            File::options()
                .read(true)
                .write(true)
                .custom_flags(0x100)
                .open(name)?
        };
        size(&s, c, r);
        let mut k = base(cmd);
        k.env("TERM", "xterm-256color")
            .stdin(Stdio::from(s.try_clone()?))
            .stdout(Stdio::from(s.try_clone()?))
            .stderr(Stdio::from(s));
        k.pre_exec(|| {
            ck(setsid())?;
            ck(ioctl(0, 0x540e, 0))?;
            Ok(())
        });
        Ok((Kid(k.spawn()?), m.try_clone()?, m.try_clone()?, m))
    }
}
pub type Term = File;
pub struct Kid(Child);
impl Kid {
    pub fn id(&self) -> u32 {
        self.0.id()
    }
    pub fn poll(&mut self) -> io::Result<Option<i32>> {
        Ok(self.0.try_wait()?.map(code))
    }
    pub fn wait(&mut self) {
        let _ = self.0.wait();
    }
}
fn code(s: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0))
}
/// 頼む側の端末を、そのまま通す形にする
pub struct Raw(String);
impl Raw {
    pub fn new() -> Option<Raw> {
        let o = Command::new("stty")
            .arg("-g")
            .stdin(Stdio::inherit())
            .output()
            .ok()?;
        let g = String::from_utf8(o.stdout).ok()?.trim().to_owned();
        Command::new("stty")
            .args(["raw", "-echo"])
            .stdin(Stdio::inherit())
            .status()
            .ok()?
            .success()
            .then_some(Raw(g))
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        let _ = Command::new("stty")
            .arg(&self.0)
            .stdin(Stdio::inherit())
            .status();
    }
}
pub fn plain(cmd: &str) -> io::Result<Child> {
    let mut k = base(cmd);
    k.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    unsafe {
        k.pre_exec(|| {
            ck(setsid())?;
            Ok(())
        });
    }
    k.spawn()
}
/// 親と切り離して起こす。親が止まっても続く（systemd の係から起こしたときは、係を KillMode=process にしておく）
pub fn apart(c: &mut Command) -> io::Result<Child> {
    unsafe {
        c.pre_exec(|| {
            ck(setsid())?;
            Ok(())
        });
    }
    c.spawn()
}
