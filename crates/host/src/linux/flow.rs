//! 画面の流れ（PipeWire）を受け取る。決まりのとおりに直接話す: 受け手として名乗り、絵の形を決め、共有の置き場を見て、見終わったら合図を返す
//! 並びと番号は PipeWire 1.0.5 の公開された定義で確かめた
use crate::dbus::recv;
use std::{
    collections::{HashMap, VecDeque},
    io::{Error, ErrorKind, Result, Write},
    os::{
        fd::{AsRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering::*},
    time::{Duration, Instant},
};
/// やり取りの中身（SPA の pod）
#[derive(Clone, Debug, PartialEq)]
enum P {
    No,
    Bool(bool),
    Id(u32),
    Int(i32),
    Long(i64),
    Str(String),
    Rect(u32, u32),
    Frac(u32, u32),
    Fd(i64),
    Struct(Vec<P>),
    Obj(u32, u32, Vec<(u32, P)>),
    /// 選べる範囲。1 範囲・3 どれか・4 印の組み合わせ
    Choice(u32, Vec<P>),
    Raw(u32, Vec<u8>),
}
fn u4(d: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?))
}
impl P {
    fn body(&self) -> (u32, Vec<u8>) {
        match self {
            P::No => (1, vec![]),
            P::Bool(v) => (2, (*v as u32).to_le_bytes().into()),
            P::Id(v) => (3, v.to_le_bytes().into()),
            P::Int(v) => (4, v.to_le_bytes().into()),
            P::Long(v) => (5, v.to_le_bytes().into()),
            P::Str(v) => (8, [v.as_bytes(), &[0]].concat()),
            P::Rect(a, b) => (10, [a.to_le_bytes(), b.to_le_bytes()].concat()),
            P::Frac(a, b) => (11, [a.to_le_bytes(), b.to_le_bytes()].concat()),
            P::Fd(v) => (18, v.to_le_bytes().into()),
            P::Struct(l) => {
                let mut b = vec![];
                for p in l {
                    p.put(&mut b)
                }
                (14, b)
            }
            P::Obj(t, i, l) => {
                let mut b = [t.to_le_bytes(), i.to_le_bytes()].concat();
                for (k, p) in l {
                    b.extend(k.to_le_bytes());
                    b.extend([0; 4]);
                    p.put(&mut b)
                }
                (15, b)
            }
            P::Choice(k, l) => {
                let (t, one) = l[0].body();
                let mut b = [
                    k.to_le_bytes(),
                    [0; 4],
                    (one.len() as u32).to_le_bytes(),
                    t.to_le_bytes(),
                ]
                .concat();
                for p in l {
                    b.extend(p.body().1)
                }
                (19, b)
            }
            P::Raw(t, b) => (*t, b.clone()),
        }
    }
    fn put(&self, o: &mut Vec<u8>) {
        let (t, b) = self.body();
        o.extend((b.len() as u32).to_le_bytes());
        o.extend(t.to_le_bytes());
        o.extend(b);
        while o.len() % 8 != 0 {
            o.push(0)
        }
    }
    /// 1 つ読む。読んだ長さも返す
    fn get(d: &[u8], deep: u32) -> Option<(P, usize)> {
        let (n, t) = (u4(d, 0)? as usize, u4(d, 4)?);
        let b = d.get(8..8usize.checked_add(n)?)?;
        Some((P::from(t, b, deep)?, (8 + n).next_multiple_of(8)))
    }
    fn from(t: u32, b: &[u8], deep: u32) -> Option<P> {
        if deep > 20 {
            return None;
        }
        let l8 = || Some(i64::from_le_bytes(b.get(..8)?.try_into().ok()?));
        Some(match t {
            1 => P::No,
            2 => P::Bool(u4(b, 0)? != 0),
            3 => P::Id(u4(b, 0)?),
            4 => P::Int(u4(b, 0)? as i32),
            5 => P::Long(l8()?),
            8 => P::Str(String::from_utf8_lossy(b.strip_suffix(&[0]).unwrap_or(b)).into_owned()),
            10 => P::Rect(u4(b, 0)?, u4(b, 4)?),
            11 => P::Frac(u4(b, 0)?, u4(b, 4)?),
            18 => P::Fd(l8()?),
            14 => {
                let (mut l, mut i) = (vec![], 0);
                while i + 8 <= b.len() {
                    let (p, n) = P::get(&b[i..], deep + 1)?;
                    l.push(p);
                    i += n
                }
                P::Struct(l)
            }
            15 => {
                let (mut l, mut i) = (vec![], 8);
                while i + 16 <= b.len() {
                    let k = u4(b, i)?;
                    let (p, n) = P::get(&b[i + 8..], deep + 1)?;
                    l.push((k, p));
                    i += 8 + n
                }
                P::Obj(u4(b, 0)?, u4(b, 4)?, l)
            }
            19 => {
                let (k, n, t) = (u4(b, 0)?, u4(b, 8)? as usize, u4(b, 12)?);
                if n == 0 {
                    return None;
                }
                P::Choice(
                    k,
                    b[16..]
                        .chunks_exact(n)
                        .map(|c| P::from(t, c, deep + 1))
                        .collect::<Option<_>>()?,
                )
            }
            t => P::Raw(t, b.into()),
        })
    }
    fn int(&self) -> Option<i64> {
        match self {
            P::Int(v) => Some(*v as i64),
            P::Id(v) => Some(*v as i64),
            P::Long(v) | P::Fd(v) => Some(*v),
            P::Bool(v) => Some(*v as i64),
            P::Choice(_, l) => l.first()?.int(),
            _ => None,
        }
    }
    fn list(&self) -> &[P] {
        match self {
            P::Struct(l) => l,
            _ => &[],
        }
    }
    fn key(&self, k: u32) -> Option<&P> {
        match self {
            P::Obj(_, _, l) => l.iter().find(|x| x.0 == k).map(|x| match &x.1 {
                P::Choice(_, l) if !l.is_empty() => &l[0],
                p => p,
            }),
            _ => None,
        }
    }
}
fn dict(l: &[(&str, &str)]) -> P {
    let mut v = vec![P::Int(l.len() as i32)];
    for (a, b) in l {
        v.push(P::Str(a.to_string()));
        v.push(P::Str(b.to_string()))
    }
    P::Struct(v)
}
extern "C" {
    fn mmap(a: usize, n: usize, p: i32, f: i32, d: i32, o: i64) -> *mut u8;
    fn munmap(a: *mut u8, n: usize) -> i32;
    fn poll(p: *mut Poll, n: u64, t: i32) -> i32;
    fn read(f: i32, b: *mut std::ffi::c_void, n: usize) -> isize;
    fn write(f: i32, b: *const std::ffi::c_void, n: usize) -> isize;
    fn fstat(f: i32, b: *mut u64) -> i32;
    fn clock_gettime(c: i32, t: *mut [i64; 2]) -> i32;
}
#[repr(C)]
struct Poll {
    f: i32,
    e: i16,
    r: i16,
}
/// 共有の置き場の一部
struct Map {
    base: *mut u8,
    all: usize,
    p: *mut u8,
    n: usize,
}
unsafe impl Send for Map {}
impl Drop for Map {
    fn drop(&mut self) {
        unsafe {
            munmap(self.base, self.all);
        }
    }
}
impl Map {
    pub(crate) fn new(f: RawFd, at: usize, n: usize, w: bool) -> Result<Map> {
        let mut st = [0u64; 32];
        if n == 0
            || unsafe { fstat(f, st.as_mut_ptr()) } != 0
            || (st[6] as usize) < at.checked_add(n).ok_or(ErrorKind::InvalidData)?
        {
            return Err(Error::other("共有の置き場の大きさが合いません"));
        }
        let skip = at % 4096;
        let all = n + skip;
        let b = unsafe { mmap(0, all, if w { 3 } else { 1 }, 1, f, (at - skip) as i64) };
        if b as isize == -1 {
            return Err(Error::last_os_error());
        }
        Ok(Map {
            base: b,
            all,
            p: unsafe { b.add(skip) },
            n,
        })
    }
    fn a32(&self, i: usize) -> &AtomicU32 {
        assert!(i + 4 <= self.n);
        unsafe { &*self.p.add(i).cast() }
    }
}
fn now() -> u64 {
    let mut t = [0; 2];
    unsafe {
        clock_gettime(1, &mut t);
    }
    (t[0] * 1_000_000_000 + t[1]) as u64
}
/// 絵 1 枚分の置き場
struct Slot {
    head: Map,
    chunk: usize,
    data: Map,
}
pub struct Flow {
    s: UnixStream,
    b: Vec<u8>,
    fds: VecDeque<OwnedFd>,
    seq: u32,
    mem: HashMap<u32, (OwnedFd, bool)>,
    me: Option<Map>,
    wake: Option<OwnedFd>,
    done: Option<OwnedFd>,
    next: HashMap<u32, (OwnedFd, Map)>,
    slots: Vec<Slot>,
    io: HashMap<u32, Map>,
    fmt: Option<(P, usize, usize)>,
    flip: i32,
    /// 最後に見た置き場
    seen: Option<usize>,
}
const NODE: u32 = 2;
impl Flow {
    /// node は、mutter.rs でもらった流れの番号
    pub fn new(node: u32) -> Result<Flow> {
        let run = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .ok_or(ErrorKind::NotFound)?;
        let s = UnixStream::connect(run.join("pipewire-0"))?;
        let mut f = Flow {
            s,
            b: vec![],
            fds: VecDeque::new(),
            seq: 0,
            mem: HashMap::new(),
            me: None,
            wake: None,
            done: None,
            next: HashMap::new(),
            slots: vec![],
            io: HashMap::new(),
            fmt: None,
            flip: 0,
            seen: None,
        };
        f.post(0, 1, vec![P::Int(4)])?;
        f.post(1, 2, vec![dict(&[("application.name", "tsunagu")])])?;
        let to = node.to_string();
        f.post(
            0,
            6,
            vec![
                P::Str("client-node".into()),
                P::Str("PipeWire:Interface:ClientNode".into()),
                P::Int(5),
                dict(&[
                    ("node.name", "tsunagu"),
                    ("media.name", "画面の流れ"),
                    ("media.type", "Video"),
                    ("media.category", "Capture"),
                    ("media.role", "Screen"),
                    ("media.class", "Stream/Input/Video"),
                    ("node.autoconnect", "true"),
                    ("node.target", &to),
                    ("node.dont-reconnect", "true"),
                ]),
                P::Int(NODE as i32),
            ],
        )?;
        f.post(
            NODE,
            2,
            vec![
                P::Int(2),
                P::Int(0),
                P::Struct(vec![
                    P::Int(1),
                    P::Int(0),
                    P::Long(1),
                    P::Long(0),
                    P::Int(0),
                    P::Int(0),
                ]),
            ],
        )?;
        f.port()?;
        f.post(NODE, 4, vec![P::Bool(true)])?;
        Ok(f)
    }
    fn post(&mut self, id: u32, op: u8, l: Vec<P>) -> Result<()> {
        let mut d = vec![];
        P::Struct(l).put(&mut d);
        let mut m = [id, (op as u32) << 24 | d.len() as u32, self.seq, 0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>();
        self.seq = (self.seq + 1) & 0x3fff_ffff;
        m.extend(d);
        self.s.write_all(&m)
    }
    /// 受け口の様子を伝える: 受けられる絵の形、決まった形、置き場の希望
    fn port(&mut self) -> Result<()> {
        let any = P::Obj(
            0x40003,
            3,
            vec![
                (1, P::Id(2)),
                (2, P::Id(1)),
                (0x20001, P::Id(8)),
                (
                    0x20003,
                    P::Choice(
                        1,
                        vec![P::Rect(1920, 1080), P::Rect(1, 1), P::Rect(16000, 16000)],
                    ),
                ),
                (0x20004, P::Frac(0, 1)),
                (
                    0x20005,
                    P::Choice(1, vec![P::Frac(60, 1), P::Frac(1, 1), P::Frac(240, 1)]),
                ),
            ],
        );
        let mut l = vec![any];
        if let Some((p, ..)) = &self.fmt {
            l.push(p.clone());
            l.push(P::Obj(
                0x40004,
                5,
                vec![
                    (1, P::Choice(1, vec![P::Int(4), P::Int(2), P::Int(8)])),
                    (2, P::Int(1)),
                    (
                        6,
                        P::Choice(4, vec![P::Int(1 << 2 | 1 << 1), P::Int(1 << 2 | 1 << 1)]),
                    ),
                ],
            ))
        }
        self.flip ^= 1;
        let on = self.fmt.is_some();
        let mut m = vec![P::Int(0), P::Int(0), P::Int(3), P::Int(l.len() as i32)];
        m.extend(l);
        m.push(P::Struct(vec![
            P::Long(1 | 8),
            P::Long(0),
            P::Int(0),
            P::Int(1),
            P::Int(0),
            P::Int(3),
            P::Id(3),
            P::Int(2),
            P::Id(4),
            P::Int(if on { 6 } else { 4 } | self.flip),
            P::Id(5),
            P::Int(if on { 2 } else { 0 } | self.flip),
        ]));
        self.post(NODE, 3, m)
    }
    fn fd(l: &mut Vec<Option<OwnedFd>>, p: &P) -> Option<OwnedFd> {
        l.get_mut(usize::try_from(p.int()?).ok()?)?.take()
    }
    fn map(&self, id: i64, at: i64, n: i64) -> Result<Map> {
        let (f, w) = self
            .mem
            .get(&(id as u32))
            .ok_or_else(|| Error::other("知らない置き場"))?;
        Map::new(f.as_raw_fd(), at as u32 as usize, n as u32 as usize, *w)
    }
    fn heard(&mut self, id: u32, op: u8, p: P, mut fd: Vec<Option<OwnedFd>>) -> Result<()> {
        let l = p.list();
        let n = |i: usize| l.get(i).and_then(P::int).unwrap_or(-1);
        let none = |v: i64| v as u32 == u32::MAX;
        match (id, op) {
            (0, 2) => self.post(0, 3, vec![P::Int(n(0) as i32), P::Int(n(1) as i32)])?,
            (0, 3) => {
                return Err(Error::other(format!(
                    "画面の流れの係に断られました（{:?}）",
                    l
                )));
            }
            (0, 6) => {
                if let Some(f) = l.get(2).and_then(|p| Flow::fd(&mut fd, p)) {
                    self.mem.insert(n(0) as u32, (f, n(3) & 2 != 0));
                }
            }
            (0, 7) => {
                self.mem.remove(&(n(0) as u32));
            }
            (NODE, 0) => {
                self.wake = l.first().and_then(|p| Flow::fd(&mut fd, p));
                self.done = l.get(1).and_then(|p| Flow::fd(&mut fd, p));
                self.me = Some(self.map(n(2), n(3), n(4))?);
                self.post(NODE, 4, vec![P::Bool(true)])?
            }
            (NODE, 7) if n(2) == 4 => {
                self.slots.clear();
                self.fmt = match l.get(4) {
                    Some(p @ P::Obj(..)) => match p.key(0x20003) {
                        Some(P::Rect(w, h))
                            if (1..=16000).contains(w) && (1..=16000).contains(h) =>
                        {
                            Some((
                                P::Obj(
                                    0x40003,
                                    4,
                                    match p {
                                        P::Obj(_, _, l) => l.clone(),
                                        _ => vec![],
                                    },
                                ),
                                *w as usize,
                                *h as usize,
                            ))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                self.port()?
            }
            (NODE, 8) => {
                self.slots.clear();
                self.seen = None;
                let mut i = 5;
                for _ in 0..n(4).clamp(0, 64) {
                    let (mem, at, size, metas) = (n(i), n(i + 1), n(i + 2), n(i + 3));
                    i += 4;
                    let mut c = 0;
                    for _ in 0..metas.clamp(0, 16) {
                        c += (n(i + 1).max(0) as usize).next_multiple_of(8);
                        i += 2
                    }
                    let datas = n(i);
                    i += 1;
                    let (ty, d, off, max) = (n(i), n(i + 1), n(i + 3), n(i + 4));
                    i += 5 * datas.clamp(0, 16) as usize;
                    if datas < 1 {
                        return Err(Error::other("絵の置き場がありません"));
                    }
                    let head = self.map(mem, at, size)?;
                    if c + 16 > head.n {
                        return Err(ErrorKind::InvalidData.into());
                    }
                    let data = match ty {
                        4 => self.map(d, off, max)?,
                        1 => self.map(mem, at + d, max)?,
                        _ => return Err(Error::other("この置き場の種類には対応していません")),
                    };
                    self.slots.push(Slot {
                        head,
                        chunk: c,
                        data,
                    })
                }
            }
            (NODE, 9) if n(3) == 1 => {
                let k = n(2) as u32;
                if none(n(4)) {
                    self.io.remove(&k);
                } else {
                    let m = self.map(n(4), n(5), n(6))?;
                    if m.n < 8 {
                        return Err(ErrorKind::InvalidData.into());
                    }
                    self.io.insert(k, m);
                }
            }
            (NODE, 10) => {
                let k = n(0) as u32;
                if none(n(2)) {
                    self.next.remove(&k);
                } else if let Some(f) = l.get(1).and_then(|p| Flow::fd(&mut fd, p)) {
                    let m = self.map(n(2), n(3), n(4))?;
                    if m.n < 40 {
                        return Err(ErrorKind::InvalidData.into());
                    }
                    self.next.insert(k, (f, m));
                }
            }
            _ => (),
        }
        Ok(())
    }
    /// 届いた物を片づけ、新しい絵があれば f(幅, 高さ, 1 行の長さ, 中身) を呼ぶ。絵があったら true。t は待つ長さ
    pub fn next(
        &mut self,
        t: Duration,
        f: &mut dyn FnMut(usize, usize, usize, &[u8]),
    ) -> Result<bool> {
        let end = Instant::now() + t;
        loop {
            while self.b.len() >= 16 {
                let u = |i: usize| u4(&self.b, i).unwrap();
                let (id, op, n, k) = (
                    u(0),
                    (u(4) >> 24) as u8,
                    (u(4) & 0xff_ffff) as usize,
                    u(12) as usize,
                );
                if self.b.len() < 16 + n {
                    break;
                }
                let d: Vec<u8> = self.b.drain(..16 + n).collect();
                let fd: Vec<_> = (0..k.min(self.fds.len()))
                    .map(|_| self.fds.pop_front())
                    .collect();
                if let Some((p, _)) = P::get(&d[16..], 0) {
                    self.heard(id, op, p, fd)?
                }
            }
            let mut p = [
                Poll {
                    f: self.s.as_raw_fd(),
                    e: 1,
                    r: 0,
                },
                Poll {
                    f: self.wake.as_ref().map_or(-1, |f| f.as_raw_fd()),
                    e: 1,
                    r: 0,
                },
            ];
            let left = end.saturating_duration_since(Instant::now());
            if unsafe { poll(p.as_mut_ptr(), 2, left.as_micros().div_ceil(1000) as i32) } < 0 {
                let e = Error::last_os_error();
                if e.kind() == ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            if p[0].r != 0 {
                let mut k = [0; 65536];
                match recv(&self.s, &mut k, &mut self.fds) {
                    Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                    Ok(n) => self.b.extend_from_slice(&k[..n]),
                    Err(e) if e.kind() == ErrorKind::Interrupted => (),
                    Err(e) => return Err(e),
                }
            }
            if p[1].r & 1 != 0 && self.turn(f) {
                return Ok(true);
            }
            if left.is_zero() {
                return Ok(false);
            }
        }
    }
    /// 最後の絵を、もう一度見る（止まっている画面なら、置き場にそのまま残っている）
    pub fn again(&self, f: &mut dyn FnMut(usize, usize, usize, &[u8])) -> bool {
        self.seen.is_some_and(|k| self.look(k, f))
    }
    fn look(&self, k: usize, f: &mut dyn FnMut(usize, usize, usize, &[u8])) -> bool {
        let (Some(s), Some((_, w, h))) = (self.slots.get(k), &self.fmt) else {
            return false;
        };
        let ck = |i: usize| s.head.a32(s.chunk + i * 4).load(Relaxed);
        let (off, size, stride, fl) = (
            ck(0) as usize % s.data.n.max(1),
            ck(1) as usize,
            ck(2) as i32,
            ck(3),
        );
        if fl & 1 != 0 || size == 0 || stride < (*w * 4) as i32 {
            return false;
        }
        let (st, need) = (stride as usize, (*h - 1) * stride as usize + w * 4);
        if off + need > s.data.n {
            return false;
        }
        f(*w, *h, st, unsafe {
            std::slice::from_raw_parts(s.data.p.add(off), need)
        });
        true
    }
    /// 自分の番が来た。絵を見て、次の人たちに合図する
    fn turn(&mut self, f: &mut dyn FnMut(usize, usize, usize, &[u8])) -> bool {
        let mut c = 0u64;
        if let Some(w) = &self.wake {
            unsafe {
                read(w.as_raw_fd(), (&raw mut c).cast(), 8);
            }
        }
        let Some(me) = &self.me else { return false };
        let at = |m: &Map, i: usize| unsafe { &*m.p.add(i).cast::<AtomicU64>() };
        if me.n < 56 {
            return false;
        }
        me.a32(0).store(2, SeqCst);
        at(me, 40).store(now(), Relaxed);
        let mut got = false;
        let mut seen = None;
        for io in self.io.values() {
            if io.a32(0).load(Acquire) & 2 == 0 {
                continue;
            }
            let k = io.a32(4).load(Relaxed) as usize;
            if self.look(k, f) {
                got = true;
                seen = Some(k)
            }
            io.a32(0).store(1, Release)
        }
        me.a32(8).store(1, Relaxed);
        me.a32(0).store(3, SeqCst);
        at(me, 48).store(now(), Relaxed);
        for (f, m) in self.next.values() {
            let left = unsafe { &*m.p.add(16).cast::<AtomicI32>() };
            if left.fetch_sub(1, SeqCst) == 1 {
                m.a32(0).store(1, SeqCst);
                at(m, 32).store(now(), Relaxed);
                let one = 1u64;
                unsafe {
                    write(f.as_raw_fd(), (&raw const one).cast(), 8);
                }
            }
        }
        if seen.is_some() {
            self.seen = seen
        }
        got
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pods() {
        let v = P::Struct(vec![
            P::Int(-3),
            P::No,
            P::Str("日本".into()),
            P::Bool(true),
            P::Obj(
                0x40003,
                4,
                vec![
                    (1, P::Id(2)),
                    (
                        0x20003,
                        P::Choice(1, vec![P::Rect(3, 4), P::Rect(1, 1), P::Rect(9, 9)]),
                    ),
                    (7, P::Long(-9)),
                ],
            ),
            dict(&[("a", "b")]),
            P::Fd(1),
            P::Frac(0, 1),
        ]);
        let mut b = vec![];
        v.put(&mut b);
        assert_eq!(P::get(&b, 0).unwrap(), (v.clone(), b.len()));
        assert_eq!(v.list()[4].key(0x20003), Some(&P::Rect(3, 4)));
        let mut r = 5u64;
        for _ in 0..40_000 {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            let mut d = b.clone();
            let i = r as usize % d.len();
            d[i] = (r >> 30) as u8;
            d.truncate(d.len() - (r >> 50) as usize % 9);
            let _ = P::get(&d, 0);
        }
    }
}
