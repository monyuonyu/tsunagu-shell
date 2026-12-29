//! D-Bus（机のソフトどうしの会話の決まり）と、直接話す。頼む・知らせを受ける・頼まれて答える・ファイルの口を渡し合う
use std::{
    collections::VecDeque,
    io::{Error, ErrorKind, Result, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
    time::{Duration, Instant},
};
/// 中身。A は中身の形も持つ（空でも形が要る）
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Y(u8),
    B(bool),
    N(i16),
    Q(u16),
    I(i32),
    U(u32),
    X(i64),
    T(u64),
    D(f64),
    S(String),
    O(String),
    G(String),
    H(u32),
    A(String, Vec<V>),
    R(Vec<V>),
    E(Box<V>, Box<V>),
    W(Box<V>),
}
pub fn s(v: &str) -> V {
    V::S(v.into())
}
pub fn o(v: &str) -> V {
    V::O(v.into())
}
/// 名前と値の表（a{sv}）
pub fn table(l: Vec<(&str, V)>) -> V {
    V::A(
        "{sv}".into(),
        l.into_iter()
            .map(|(k, v)| V::E(Box::new(s(k)), Box::new(V::W(Box::new(v)))))
            .collect(),
    )
}
impl V {
    pub fn sig(&self) -> String {
        match self {
            V::Y(_) => "y".into(),
            V::B(_) => "b".into(),
            V::N(_) => "n".into(),
            V::Q(_) => "q".into(),
            V::I(_) => "i".into(),
            V::U(_) => "u".into(),
            V::X(_) => "x".into(),
            V::T(_) => "t".into(),
            V::D(_) => "d".into(),
            V::S(_) => "s".into(),
            V::O(_) => "o".into(),
            V::G(_) => "g".into(),
            V::H(_) => "h".into(),
            V::A(e, _) => format!("a{e}"),
            V::R(l) => format!("({})", l.iter().map(V::sig).collect::<String>()),
            V::E(k, v) => format!("{{{}{}}}", k.sig(), v.sig()),
            V::W(_) => "v".into(),
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            V::S(t) | V::O(t) | V::G(t) => Some(t),
            V::W(v) => v.text(),
            _ => None,
        }
    }
    pub fn num(&self) -> Option<i64> {
        Some(match self {
            V::Y(v) => *v as i64,
            V::B(v) => *v as i64,
            V::N(v) => *v as i64,
            V::Q(v) => *v as i64,
            V::I(v) => *v as i64,
            V::U(v) | V::H(v) => *v as i64,
            V::X(v) => *v,
            V::T(v) => *v as i64,
            V::W(v) => return v.num(),
            _ => return None,
        })
    }
    pub fn list(&self) -> &[V] {
        match self {
            V::A(_, l) | V::R(l) => l,
            V::W(v) => v.list(),
            _ => &[],
        }
    }
    /// 表から名前で引く
    pub fn get(&self, k: &str) -> Option<&V> {
        self.list().iter().find_map(|e| match e {
            V::E(n, v) if n.text() == Some(k) => Some(match &**v {
                V::W(v) => &**v,
                v => v,
            }),
            _ => None,
        })
    }
    fn put(&self, b: &mut Vec<u8>) {
        let pad = |b: &mut Vec<u8>, n: usize| {
            while b.len() % n != 0 {
                b.push(0)
            }
        };
        match self {
            V::Y(v) => b.push(*v),
            V::B(v) => V::U(*v as u32).put(b),
            V::N(v) => {
                pad(b, 2);
                b.extend(v.to_le_bytes())
            }
            V::Q(v) => {
                pad(b, 2);
                b.extend(v.to_le_bytes())
            }
            V::I(v) => {
                pad(b, 4);
                b.extend(v.to_le_bytes())
            }
            V::U(v) | V::H(v) => {
                pad(b, 4);
                b.extend(v.to_le_bytes())
            }
            V::X(v) => {
                pad(b, 8);
                b.extend(v.to_le_bytes())
            }
            V::T(v) => {
                pad(b, 8);
                b.extend(v.to_le_bytes())
            }
            V::D(v) => {
                pad(b, 8);
                b.extend(v.to_le_bytes())
            }
            V::S(v) | V::O(v) => {
                V::U(v.len() as u32).put(b);
                b.extend(v.as_bytes());
                b.push(0)
            }
            V::G(v) => {
                b.push(v.len() as u8);
                b.extend(v.as_bytes());
                b.push(0)
            }
            V::A(e, l) => {
                V::U(0).put(b);
                let at = b.len() - 4;
                pad(b, align(e.as_bytes()));
                let from = b.len();
                for v in l {
                    v.put(b)
                }
                let n = (b.len() - from) as u32;
                b[at..at + 4].copy_from_slice(&n.to_le_bytes())
            }
            V::R(l) => {
                pad(b, 8);
                for v in l {
                    v.put(b)
                }
            }
            V::E(k, v) => {
                pad(b, 8);
                k.put(b);
                v.put(b)
            }
            V::W(v) => {
                V::G(v.sig()).put(b);
                v.put(b)
            }
        }
    }
}
fn align(s: &[u8]) -> usize {
    match s.first() {
        Some(b'y' | b'g' | b'v') => 1,
        Some(b'n' | b'q') => 2,
        Some(b'x' | b't' | b'd' | b'(' | b'{') => 8,
        _ => 4,
    }
}
/// 形の頭の 1 つ分の長さ
fn one(s: &[u8]) -> Option<usize> {
    match s.first()? {
        b'a' => Some(1 + one(&s[1..])?),
        c @ (b'(' | b'{') => {
            let end = if *c == b'(' { b')' } else { b'}' };
            let mut i = 1;
            while *s.get(i)? != end {
                i += one(&s[i..])?
            }
            Some(i + 1)
        }
        b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b's' | b'o' | b'g'
        | b'h' | b'v' => Some(1),
        _ => None,
    }
}
struct Eat<'a> {
    d: &'a [u8],
    i: usize,
}
impl<'a> Eat<'a> {
    fn pad(&mut self, n: usize) -> Option<()> {
        self.i = self.i.next_multiple_of(n);
        (self.i <= self.d.len()).then_some(())
    }
    fn raw(&mut self, n: usize) -> Option<&'a [u8]> {
        let r = self.d.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(r)
    }
    fn u32(&mut self) -> Option<u32> {
        self.pad(4)?;
        Some(u32::from_le_bytes(self.raw(4)?.try_into().ok()?))
    }
    fn str(&mut self, n: usize) -> Option<String> {
        let t = String::from_utf8(self.raw(n)?.to_vec()).ok()?;
        (self.raw(1)? == [0]).then_some(t)
    }
    fn val(&mut self, s: &[u8], deep: u32) -> Option<V> {
        if deep > 40 {
            return None;
        }
        Some(match s[0] {
            b'y' => V::Y(self.raw(1)?[0]),
            b'b' => V::B(self.u32()? != 0),
            b'n' => {
                self.pad(2)?;
                V::N(i16::from_le_bytes(self.raw(2)?.try_into().ok()?))
            }
            b'q' => {
                self.pad(2)?;
                V::Q(u16::from_le_bytes(self.raw(2)?.try_into().ok()?))
            }
            b'i' => V::I(self.u32()? as i32),
            b'u' => V::U(self.u32()?),
            b'h' => V::H(self.u32()?),
            b'x' => {
                self.pad(8)?;
                V::X(i64::from_le_bytes(self.raw(8)?.try_into().ok()?))
            }
            b't' => {
                self.pad(8)?;
                V::T(u64::from_le_bytes(self.raw(8)?.try_into().ok()?))
            }
            b'd' => {
                self.pad(8)?;
                V::D(f64::from_le_bytes(self.raw(8)?.try_into().ok()?))
            }
            b's' | b'o' => {
                let n = self.u32()? as usize;
                let t = self.str(n)?;
                if s[0] == b's' {
                    V::S(t)
                } else {
                    V::O(t)
                }
            }
            b'g' => {
                let n = self.raw(1)?[0] as usize;
                V::G(self.str(n)?)
            }
            b'v' => {
                let n = self.raw(1)?[0] as usize;
                let t = self.str(n)?;
                if one(t.as_bytes())? != t.len() {
                    return None;
                }
                V::W(Box::new(self.val(t.as_bytes(), deep + 1)?))
            }
            b'a' => {
                let n = self.u32()? as usize;
                self.pad(align(&s[1..]))?;
                let end = self.i.checked_add(n)?;
                if end > self.d.len() {
                    return None;
                }
                let mut l = vec![];
                while self.i < end {
                    l.push(self.val(&s[1..], deep + 1)?)
                }
                if self.i != end {
                    return None;
                }
                V::A(String::from_utf8(s[1..one(s)?].to_vec()).ok()?, l)
            }
            b'(' => {
                self.pad(8)?;
                let mut l = vec![];
                let mut i = 1;
                while s[i] != b')' {
                    l.push(self.val(&s[i..], deep + 1)?);
                    i += one(&s[i..])?
                }
                V::R(l)
            }
            b'{' => {
                self.pad(8)?;
                let k = self.val(&s[1..], deep + 1)?;
                V::E(
                    Box::new(k),
                    Box::new(self.val(&s[1 + one(&s[1..])?..], deep + 1)?),
                )
            }
            _ => return None,
        })
    }
}
/// 1 通。kind は 1 頼み・2 返事・3 断り・4 知らせ
#[derive(Debug, Default)]
pub struct Msg {
    pub kind: u8,
    pub serial: u32,
    pub path: String,
    pub face: String,
    pub name: String,
    pub from: String,
    pub bad: String,
    reply: u32,
    pub body: Vec<V>,
    pub fds: Vec<OwnedFd>,
}
fn read(d: &[u8]) -> Option<Msg> {
    let mut m = Msg {
        kind: d[1],
        ..Msg::default()
    };
    let mut e = Eat { d, i: 4 };
    e.u32()?;
    m.serial = e.u32()?;
    let mut sig = String::new();
    for f in e.val(b"a(yv)", 0)?.list() {
        if let [V::Y(k), v] = f.list() {
            let t = || v.text().unwrap_or("").to_owned();
            match k {
                1 => m.path = t(),
                2 => m.face = t(),
                3 => m.name = t(),
                4 => m.bad = t(),
                5 => m.reply = v.num()? as u32,
                7 => m.from = t(),
                8 => sig = t(),
                _ => (),
            }
        }
    }
    e.pad(8)?;
    let mut s = sig.as_bytes();
    while !s.is_empty() {
        let n = one(s)?;
        m.body.push(e.val(s, 0)?);
        s = &s[n..]
    }
    Some(m)
}
#[repr(C)]
struct Iov {
    p: *mut u8,
    n: usize,
}
#[repr(C)]
struct Hdr {
    name: usize,
    nl: u32,
    iov: *mut Iov,
    ni: usize,
    ctl: *mut u64,
    nc: usize,
    fl: i32,
}
extern "C" {
    fn sendmsg(f: i32, m: *const Hdr, fl: i32) -> isize;
    fn recvmsg(f: i32, m: *mut Hdr, fl: i32) -> isize;
    fn getuid() -> u32;
    fn fcntl(f: i32, c: i32, ...) -> i32;
}
/// 渡された口は「待たずに返す」設定のことがある。ふつうに待つ形にする
pub fn calm(f: OwnedFd) -> std::fs::File {
    unsafe {
        let n = fcntl(f.as_raw_fd(), 3);
        if n >= 0 {
            fcntl(f.as_raw_fd(), 4, n & !0x800);
        }
    }
    f.into()
}
/// ファイルの口も一緒に送る
pub fn send(s: &UnixStream, d: &[u8], fds: &[RawFd]) -> Result<()> {
    if fds.is_empty() {
        return (&mut &*s).write_all(d);
    }
    let n = 16 + fds.len() * 4;
    let mut c = vec![0u64; n.div_ceil(8)];
    c[0] = n as u64;
    c[1] = 1 | 1 << 32;
    for (i, f) in fds.iter().enumerate() {
        c[2 + i / 2] |= (*f as u32 as u64) << (32 * (i % 2))
    }
    let mut v = Iov {
        p: d.as_ptr() as *mut u8,
        n: d.len(),
    };
    let h = Hdr {
        name: 0,
        nl: 0,
        iov: &mut v,
        ni: 1,
        ctl: c.as_mut_ptr(),
        nc: c.len() * 8,
        fl: 0,
    };
    let k = unsafe { sendmsg(s.as_raw_fd(), &h, 0x4000) };
    if k < 0 {
        return Err(Error::last_os_error());
    }
    (&mut &*s).write_all(&d[k as usize..])
}
/// 届いた分と、一緒に来たファイルの口
pub fn recv(s: &UnixStream, b: &mut [u8], fds: &mut VecDeque<OwnedFd>) -> Result<usize> {
    let mut c = [0u64; 64];
    let mut v = Iov {
        p: b.as_mut_ptr(),
        n: b.len(),
    };
    let mut h = Hdr {
        name: 0,
        nl: 0,
        iov: &mut v,
        ni: 1,
        ctl: c.as_mut_ptr(),
        nc: 512,
        fl: 0,
    };
    let k = unsafe { recvmsg(s.as_raw_fd(), &mut h, 0x4000_0000) };
    if k < 0 {
        return Err(Error::last_os_error());
    }
    let mut i = 0;
    while i * 8 + 16 <= h.nc {
        let n = c[i] as usize;
        if n < 16 {
            break;
        }
        if c[i + 1] == 1 | 1 << 32 {
            for k in 0..(n - 16) / 4 {
                fds.push_back(unsafe {
                    OwnedFd::from_raw_fd((c[i + 2 + k / 2] >> (32 * (k % 2))) as i32)
                })
            }
        }
        i += n.div_ceil(8)
    }
    Ok(k as usize)
}
pub struct Bus {
    s: UnixStream,
    b: Vec<u8>,
    fds: VecDeque<OwnedFd>,
    serial: u32,
    late: VecDeque<Msg>,
    /// 自分の名前
    pub me: String,
}
impl Bus {
    pub fn session() -> Result<Bus> {
        let a = std::env::var("DBUS_SESSION_BUS_ADDRESS")
            .unwrap_or_else(|_| format!("unix:path=/run/user/{}/bus", unsafe { getuid() }));
        Bus::open(&a)
    }
    pub fn open(a: &str) -> Result<Bus> {
        let p = a
            .split(';')
            .find_map(|a| {
                a.strip_prefix("unix:")?.split(',').find_map(|k| {
                    k.strip_prefix("path=")
                        .map(|p| (false, p))
                        .or(k.strip_prefix("abstract=").map(|p| (true, p)))
                })
            })
            .ok_or_else(|| Error::other("つなぎ先の形が分かりません"))?;
        let p = (p.0, crate::mutter::unescape(p.1));
        let s = if p.0 {
            use std::os::linux::net::SocketAddrExt;
            UnixStream::connect_addr(&std::os::unix::net::SocketAddr::from_abstract_name(&p.1)?)?
        } else {
            UnixStream::connect(
                <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(&p.1),
            )?
        };
        let mut b = Bus {
            s,
            b: vec![],
            fds: VecDeque::new(),
            serial: 0,
            late: VecDeque::new(),
            me: String::new(),
        };
        let id: String = unsafe { getuid() }
            .to_string()
            .bytes()
            .map(|c| format!("{c:02x}"))
            .collect();
        b.s.write_all(format!("\0AUTH EXTERNAL {id}\r\n").as_bytes())?;
        b.line("OK")?;
        b.s.write_all(b"NEGOTIATE_UNIX_FD\r\n")?;
        b.line("AGREE_UNIX_FD")?;
        b.s.write_all(b"BEGIN\r\n")?;
        let r = b.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            vec![],
        )?;
        b.me = r.body.first().and_then(V::text).unwrap_or("").into();
        Ok(b)
    }
    fn line(&mut self, want: &str) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(i) = self.b.windows(2).position(|w| w == b"\r\n") {
                let l = String::from_utf8_lossy(&self.b.drain(..i + 2).collect::<Vec<_>>())
                    .into_owned();
                return if l.starts_with(want) {
                    Ok(())
                } else {
                    Err(Error::other(format!(
                        "名乗りを断られました（{}）",
                        l.trim()
                    )))
                };
            }
            if !self.more(end)? {
                return Err(ErrorKind::TimedOut.into());
            }
        }
    }
    fn more(&mut self, end: Instant) -> Result<bool> {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(false);
        }
        self.s
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let mut k = [0; 65536];
        match recv(&self.s, &mut k, &mut self.fds) {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                self.b.extend_from_slice(&k[..n]);
                Ok(true)
            }
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) =>
            {
                Ok(true)
            }
            Err(e) => Err(e),
        }
    }
    fn take(&mut self, end: Instant) -> Result<Option<Msg>> {
        loop {
            if self.b.len() >= 16 {
                let u =
                    |i: usize| u32::from_le_bytes(self.b[i..i + 4].try_into().unwrap()) as usize;
                let n = (16 + u(12)).next_multiple_of(8) + u(4);
                if self.b[0] != b'l' || n > 1 << 27 {
                    return Err(Error::other("分からない形の 1 通"));
                }
                if self.b.len() >= n {
                    let d: Vec<u8> = self.b.drain(..n).collect();
                    let mut m = read(&d).ok_or_else(|| Error::other("壊れた 1 通"))?;
                    let k = fds(&d);
                    m.fds = self.fds.drain(..k.min(self.fds.len())).collect();
                    return Ok(Some(m));
                }
            }
            if !self.more(end)? {
                return Ok(None);
            }
        }
    }
    /// 次の知らせか頼み。時間内に来なければ None
    pub fn next(&mut self, t: Duration) -> Result<Option<Msg>> {
        if let Some(m) = self.late.pop_front() {
            return Ok(Some(m));
        }
        let end = Instant::now() + t;
        loop {
            match self.take(end)? {
                Some(m) if matches!(m.kind, 1 | 4) => return Ok(Some(m)),
                Some(_) => (),
                None => return Ok(None),
            }
        }
    }
    fn post(
        &mut self,
        kind: u8,
        flags: u8,
        head: Vec<(u8, V)>,
        body: &[V],
        fds: &[RawFd],
    ) -> Result<u32> {
        self.serial += 1;
        let mut h = head;
        let sig: String = body.iter().map(V::sig).collect();
        if !sig.is_empty() {
            h.push((8, V::G(sig)))
        }
        if !fds.is_empty() {
            h.push((9, V::U(fds.len() as u32)))
        }
        let mut c = vec![];
        for v in body {
            v.put(&mut c)
        }
        let mut m = vec![b'l', kind, flags, 1];
        V::U(c.len() as u32).put(&mut m);
        V::U(self.serial).put(&mut m);
        V::A(
            "(yv)".into(),
            h.into_iter()
                .map(|(k, v)| V::R(vec![V::Y(k), V::W(Box::new(v))]))
                .collect(),
        )
        .put(&mut m);
        while m.len() % 8 != 0 {
            m.push(0)
        }
        m.extend(c);
        send(&self.s, &m, fds)?;
        Ok(self.serial)
    }
    fn head(to: &str, path: &str, face: &str, name: &str) -> Vec<(u8, V)> {
        let mut v = vec![(1, o(path)), (2, s(face)), (3, s(name))];
        if !to.is_empty() {
            v.push((6, s(to)))
        }
        v
    }
    /// 頼んで、返事を待つ。待つ間に来た知らせは取っておく
    pub fn call(
        &mut self,
        to: &str,
        path: &str,
        face: &str,
        name: &str,
        body: Vec<V>,
    ) -> Result<Msg> {
        let n = self.post(1, 0, Bus::head(to, path, face, name), &body, &[])?;
        let end = Instant::now() + Duration::from_secs(8);
        while let Some(m) = self.take(end)? {
            match m.kind {
                2 if m.reply == n => return Ok(m),
                3 if m.reply == n => {
                    return Err(Error::other(format!(
                        "{name}: {} {}",
                        m.bad,
                        m.body.first().and_then(V::text).unwrap_or("")
                    )))
                }
                1 | 4 => self.late.push_back(m),
                _ => (),
            }
        }
        Err(Error::new(
            ErrorKind::TimedOut,
            format!("{name}: 返事がありません"),
        ))
    }
    /// 頼むだけ頼む（返事は待たず、来ても捨てる）
    pub fn ask(
        &mut self,
        to: &str,
        path: &str,
        face: &str,
        name: &str,
        body: Vec<V>,
    ) -> Result<u32> {
        self.post(1, 0, Bus::head(to, path, face, name), &body, &[])
    }
    /// 返事の要らない頼み（操作はこれで、待たずに続ける）
    pub fn tell(
        &mut self,
        to: &str,
        path: &str,
        face: &str,
        name: &str,
        body: Vec<V>,
    ) -> Result<()> {
        self.post(1, 1, Bus::head(to, path, face, name), &body, &[])
            .map(|_| ())
    }
    /// 知らせを出す
    pub fn emit(&mut self, path: &str, face: &str, name: &str, body: Vec<V>) -> Result<()> {
        self.post(4, 1, Bus::head("", path, face, name), &body, &[])
            .map(|_| ())
    }
    pub fn answer(&mut self, m: &Msg, body: Vec<V>, fds: &[RawFd]) -> Result<()> {
        self.post(2, 1, vec![(5, V::U(m.serial)), (6, s(&m.from))], &body, fds)
            .map(|_| ())
    }
    pub fn refuse(&mut self, m: &Msg, why: &str) -> Result<()> {
        self.post(
            3,
            1,
            vec![
                (5, V::U(m.serial)),
                (6, s(&m.from)),
                (4, s("org.freedesktop.DBus.Error.UnknownMethod")),
            ],
            &[s(why)],
            &[],
        )
        .map(|_| ())
    }
    /// この知らせがほしい
    pub fn want(&mut self, rule: &str) -> Result<()> {
        self.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "AddMatch",
            vec![s(rule)],
        )
        .map(|_| ())
    }
}
/// 1 通に付いているファイルの口の数
fn fds(d: &[u8]) -> usize {
    let mut e = Eat { d, i: 12 };
    e.val(b"a(yv)", 0)
        .and_then(|v| {
            v.list().iter().find_map(|f| match f.list() {
                [V::Y(9), n] => n.num(),
                _ => None,
            })
        })
        .unwrap_or(0) as usize
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Vec<V> {
        vec![
            V::Y(7),
            V::D(1.5),
            s("日本"),
            V::A("s".into(), vec![]),
            V::A(
                "(iiay)".into(),
                vec![V::R(vec![
                    V::I(-1),
                    V::I(2),
                    V::A("y".into(), vec![V::Y(1), V::Y(2), V::Y(3)]),
                ])],
            ),
            table(vec![
                ("a", V::B(true)),
                ("深い", table(vec![("x", V::T(u64::MAX))])),
            ]),
            V::N(-3),
            V::X(-9),
            o("/a/b"),
            V::G("a{sv}".into()),
            V::A("{sv}".into(), vec![]),
        ]
    }
    #[test]
    fn there_and_back() {
        let mut b = vec![0; 3];
        b.clear();
        for v in sample() {
            v.put(&mut b)
        }
        let mut e = Eat { d: &b, i: 0 };
        for v in sample() {
            let t = v.sig();
            assert_eq!(one(t.as_bytes()), Some(t.len()));
            assert_eq!(e.val(t.as_bytes(), 0).unwrap(), v)
        }
        assert_eq!(e.i, b.len())
    }
    #[test]
    fn garbage() {
        let mut b = vec![];
        for v in sample() {
            v.put(&mut b)
        }
        let t: String = sample().iter().map(V::sig).collect();
        let mut r = 7u64;
        for _ in 0..40_000 {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            let mut d = b.clone();
            let i = r as usize % d.len();
            d[i] = (r >> 32) as u8;
            d.truncate(d.len() - (r >> 50) as usize % 9);
            let mut e = Eat { d: &d, i: 0 };
            let mut t = t.as_bytes();
            while !t.is_empty() {
                if e.val(t, 0).is_none() {
                    break;
                }
                t = &t[one(t).unwrap()..]
            }
        }
        let deep = "v".repeat(1);
        let mut d = vec![];
        for _ in 0..5000 {
            d.extend([1, b'v', 0])
        }
        assert!(Eat { d: &d, i: 0 }.val(deep.as_bytes(), 0).is_none());
        for bad in ["a", "(", "{s", "()x)", "z"] {
            let _ = one(bad.as_bytes());
        }
    }
}
