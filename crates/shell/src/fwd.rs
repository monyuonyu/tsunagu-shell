//! ポートの受け渡し（-L・-D・-R）。1 本の暗号の線に、いくつもの TCP を束ねる
//! 種類 1 ‖ 札 u32 ‖ 中身。0x40 つないで（行き先「名前:番号」） 0x41 つながった 0x42 だめだった（訳） 0x43 中身 0x44 もう送らない 0x45 切る 0x46 受け取った量（u32） 0x47 そちらの 127.0.0.1 のこの番号で待って（u16。返事は 0x41 か 0x42）
//! 札は、つないでと言う側が決める（動かす側の札は、いちばん上のビットが 1）。動かす側から手元へつなぎに来られるのは、-R で頼んだ番号の分だけで、行き先は手元が決めた所に限る
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*},
        mpsc, Arc, Condvar, Mutex,
    },
    time::Duration,
};
/// 1 本ごとに、相手の返事を待たずに送れる量と、同時の本数
const WIN: usize = 1 << 20;
const MAX_CH: usize = 200;
pub type Put = Arc<dyn Fn(&[u8]) -> bool + Send + Sync>;
type Bits = Option<Vec<u8>>;

/// あとどれだけ送ってよいか。0 のあいだは待つ
struct Room {
    n: Mutex<(usize, bool)>,
    c: Condvar,
}
impl Room {
    fn take(&self, max: usize) -> Option<usize> {
        let mut g = self.n.lock().ok()?;
        while g.0 == 0 && !g.1 {
            g = self.c.wait(g).ok()?
        }
        if g.1 {
            return None;
        }
        let k = g.0.min(max);
        g.0 -= k;
        Some(k)
    }
    fn add(&self, k: usize) {
        if let Ok(mut g) = self.n.lock() {
            g.0 = g.0.saturating_add(k).min(WIN);
            self.c.notify_all()
        }
    }
    fn shut(&self) {
        if let Ok(mut g) = self.n.lock() {
            g.1 = true;
            self.c.notify_all()
        }
    }
}
/// 1 本の TCP。debt は、届いたがまだ書き終えていない量
struct Ch {
    q: mpsc::Sender<Bits>,
    rx: Option<mpsc::Receiver<Bits>>,
    room: Arc<Room>,
    debt: Arc<AtomicUsize>,
    sock: Option<TcpStream>,
    ready: Option<mpsc::Sender<Result<(), String>>>,
}
#[derive(Clone)]
pub struct Mux {
    put: Put,
    ch: Arc<Mutex<HashMap<u32, Ch>>>,
    next: Arc<AtomicU32>,
    serve: bool,
    /// -R で頼んだ番号と、手元の行き先
    back: Arc<Mutex<HashMap<String, String>>>,
    waits: Arc<AtomicUsize>,
    gone: Arc<AtomicBool>,
}
const FAR: u32 = 1 << 31;
fn m(k: u8, id: u32, d: &[u8]) -> Vec<u8> {
    [&[k][..], &id.to_le_bytes(), d].concat()
}

impl Mux {
    /// serve＝相手に頼まれて、つなぎに行く側
    pub fn new(put: Put, serve: bool) -> Mux {
        Mux {
            put,
            ch: Default::default(),
            next: Arc::new(AtomicU32::new(if serve { FAR + 1 } else { 1 })),
            serve,
            back: Default::default(),
            waits: Default::default(),
            gone: Default::default(),
        }
    }
    fn add(&self, id: u32, ready: Option<mpsc::Sender<Result<(), String>>>) -> bool {
        let Ok(mut c) = self.ch.lock() else {
            return false;
        };
        if c.len() >= MAX_CH || c.contains_key(&id) {
            return false;
        }
        let (q, rx) = mpsc::channel();
        c.insert(
            id,
            Ch {
                q,
                rx: Some(rx),
                room: Arc::new(Room {
                    n: Mutex::new((WIN, false)),
                    c: Condvar::new(),
                }),
                debt: Default::default(),
                sock: None,
                ready,
            },
        );
        true
    }
    /// 途中でやめる。待っている係を全部起こす
    fn cut(&self, id: u32) {
        let c = self.ch.lock().ok().and_then(|mut c| c.remove(&id));
        if let Some(c) = c {
            c.room.shut();
            if let Some(s) = c.sock {
                let _ = s.shutdown(Shutdown::Both);
            }
            if let Some(r) = c.ready {
                let _ = r.send(Err("切れました".into()));
            }
        }
    }
    fn abort(&self, id: u32) {
        (self.put)(&m(0x45, id, &[]));
        self.cut(id)
    }
    pub fn close(&self) {
        self.gone.store(true, SeqCst);
        let v: Vec<u32> = self
            .ch
            .lock()
            .map(|c| c.keys().copied().collect())
            .unwrap_or_default();
        for i in v {
            self.cut(i)
        }
    }

    /// つながったあとの、2 つの向きの流し込み。両方が終わるまで戻らない
    fn pump(&self, id: u32, s: TcpStream) {
        let _ = s.set_nodelay(true);
        let (Ok(mut r), Ok(k)) = (s.try_clone(), s.try_clone()) else {
            return self.abort(id);
        };
        let mut w = s;
        let Some((rx, room, debt)) = self.ch.lock().ok().and_then(|mut c| {
            let c = c.get_mut(&id)?;
            c.sock = Some(k);
            Some((c.rx.take()?, c.room.clone(), c.debt.clone()))
        }) else {
            return;
        };
        let me = self.clone();
        let back = std::thread::spawn(move || {
            for d in rx {
                match d {
                    Some(d) => {
                        if w.write_all(&d).is_err() {
                            me.abort(id);
                            return false;
                        }
                        debt.fetch_sub(d.len(), SeqCst);
                        (me.put)(&m(0x46, id, &(d.len() as u32).to_le_bytes()));
                    }
                    None => {
                        let _ = w.shutdown(Shutdown::Write);
                        return true;
                    }
                }
            }
            false
        });
        let mut b = vec![0; 32768];
        let clean = loop {
            let Some(k) = room.take(b.len()) else {
                break false;
            };
            match r.read(&mut b[..k]) {
                Ok(0) => break true,
                Err(_) => break false,
                Ok(n) => {
                    room.add(k - n);
                    if !(self.put)(&m(0x43, id, &b[..n])) {
                        break false;
                    }
                }
            }
        };
        if clean {
            (self.put)(&m(0x44, id, &[]));
            if back.join().unwrap_or(false) {
                if let Ok(mut c) = self.ch.lock() {
                    c.remove(&id);
                }
            } else {
                self.cut(id)
            }
        } else if self.ch.lock().is_ok_and(|c| c.contains_key(&id)) {
            self.abort(id)
        }
    }
    /// 向こうから先へつないでもらう
    fn dial(&self, to: &str) -> Result<u32, String> {
        let id = self.next.fetch_add(1, SeqCst);
        let (t, r) = mpsc::channel();
        if !self.add(id, Some(t)) {
            return Err("同時の数が多すぎます".into());
        }
        if !(self.put)(&m(0x40, id, to.as_bytes())) {
            self.cut(id);
            return Err("切れました".into());
        }
        match r.recv_timeout(Duration::from_secs(25)) {
            Ok(Ok(())) => Ok(id),
            Ok(Err(e)) => {
                self.cut(id);
                Err(e)
            }
            _ => {
                self.abort(id);
                Err("返事がありません".into())
            }
        }
    }
    /// 相手の 127.0.0.1:port で待ってもらい、来た物を手元の to へつなぐ
    pub fn back(&self, port: u16, to: &str) -> Result<(), String> {
        if let Ok(mut b) = self.back.lock() {
            b.insert(port.to_string(), to.into());
        }
        let id = self.next.fetch_add(1, SeqCst);
        let (t, r) = mpsc::channel();
        if !self.add(id, Some(t)) {
            return Err("同時の数が多すぎます".into());
        }
        let y = (self.put)(&m(0x47, id, &port.to_le_bytes()));
        let r = if y {
            r.recv_timeout(Duration::from_secs(10))
        } else {
            Ok(Err("切れました".into()))
        };
        self.cut(id);
        r.unwrap_or_else(|_| Err("返事がありません".into()))
    }
    /// 頼まれた番号で待つ（自分の機械の中からだけ）。線が切れたらやめる
    fn wait(&self, port: u16) -> Result<(), String> {
        if self.waits.fetch_add(1, SeqCst) >= 16 {
            self.waits.fetch_sub(1, SeqCst);
            return Err("待つ番号が多すぎます".into());
        }
        let l = TcpListener::bind(("127.0.0.1", port))
            .and_then(|l| l.set_nonblocking(true).map(|_| l))
            .map_err(|e| {
                self.waits.fetch_sub(1, SeqCst);
                format!("相手の {port} 番で待てません（{e}）")
            })?;
        let me = self.clone();
        std::thread::spawn(move || {
            while !me.gone.load(SeqCst) {
                match l.accept() {
                    Ok((s, _)) => {
                        let me = me.clone();
                        std::thread::spawn(move || {
                            if s.set_nonblocking(false).is_ok() {
                                if let Ok(i) = me.dial(&port.to_string()) {
                                    me.pump(i, s)
                                }
                            }
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(30)),
                }
            }
            me.waits.fetch_sub(1, SeqCst);
        });
        Ok(())
    }
    /// 相手から届いた 1 通。note は、つなぎに行く先の記録
    pub fn take(&self, d: &[u8], note: impl Fn(&str)) {
        if d.len() < 5 {
            return;
        }
        let id = u32::from_le_bytes([d[1], d[2], d[3], d[4]]);
        let b = &d[5..];
        let me = self.clone();
        match d[0] {
            0x47 if self.serve && b.len() == 2 && id < FAR => {
                let p = u16::from_le_bytes([b[0], b[1]]);
                note(&format!("待つ 127.0.0.1:{p}"));
                match self.wait(p) {
                    Ok(()) => (self.put)(&m(0x41, id, &[])),
                    Err(e) => (self.put)(&m(0x42, id, e.as_bytes())),
                };
            }
            0x40 if (id < FAR) == self.serve => {
                let to = String::from_utf8_lossy(b).into_owned();
                let to = if self.serve {
                    to
                } else {
                    let Some(t) = self.back.lock().ok().and_then(|b| b.get(&to).cloned()) else {
                        (self.put)(&m(0x42, id, "頼んでいません".as_bytes()));
                        return;
                    };
                    t
                };
                if to.len() > 300 || !self.add(id, None) {
                    (self.put)(&m(0x42, id, "断りました".as_bytes()));
                    return;
                }
                note(&to);
                std::thread::spawn(move || match reach(&to) {
                    Ok(s) => {
                        if (me.put)(&m(0x41, id, &[])) {
                            me.pump(id, s)
                        }
                    }
                    Err(e) => {
                        (me.put)(&m(0x42, id, e.as_bytes()));
                        me.cut(id)
                    }
                });
            }
            0x41 | 0x42 => {
                if let Some(r) = self
                    .ch
                    .lock()
                    .ok()
                    .and_then(|mut c| c.get_mut(&id)?.ready.take())
                {
                    let _ = r.send(if d[0] == 0x41 {
                        Ok(())
                    } else {
                        Err(String::from_utf8_lossy(b)
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(300)
                            .collect())
                    });
                }
            }
            0x43 | 0x44 => {
                let bad = self.ch.lock().is_ok_and(|c| {
                    c.get(&id).is_some_and(|c| {
                        c.debt.fetch_add(b.len(), SeqCst) + b.len() > WIN
                            || c.q.send((d[0] == 0x43).then(|| b.to_vec())).is_err()
                    })
                });
                if bad {
                    self.abort(id)
                }
            }
            0x45 => self.cut(id),
            0x46 => {
                if let (Ok(c), Ok(n)) = (self.ch.lock(), <[u8; 4]>::try_from(b)) {
                    if let Some(c) = c.get(&id) {
                        c.room.add(u32::from_le_bytes(n) as usize)
                    }
                }
            }
            _ => (),
        }
    }
    /// 手元で待って、来た物を to へ（None なら SOCKS5 で行き先を聞く）。線が切れたら、呼んだ側がプログラムごと終わる
    pub fn listen(&self, l: TcpListener, to: Option<String>) {
        let me = self.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let (me, to) = (me.clone(), to.clone());
                std::thread::spawn(move || {
                    let socks = to.is_none();
                    let to = match to {
                        Some(t) => t,
                        None => {
                            let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                            let Some(t) = socks5(&mut s) else { return };
                            let _ = s.set_read_timeout(None);
                            t
                        }
                    };
                    let r = me.dial(&to);
                    if socks
                        && s.write_all(&[5, if r.is_ok() { 0 } else { 5 }, 0, 1, 0, 0, 0, 0, 0, 0])
                            .is_err()
                    {
                        if let Ok(i) = r {
                            me.abort(i)
                        }
                        return;
                    }
                    match r {
                        Ok(i) => me.pump(i, s),
                        Err(e) => eprintln!("tsh: {to} につなげません（{e}）"),
                    }
                });
            }
        });
    }
}
fn reach(to: &str) -> Result<TcpStream, String> {
    let mut e = "番地が分かりません".to_owned();
    let mut v: Vec<_> = to.to_socket_addrs().map_err(|e| e.to_string())?.collect();
    if to.starts_with("localhost:") {
        v.sort_by_key(|a| a.is_ipv6())
    } // Windows は、だれもいない ::1 を断られるまで 2 秒かかる
    for a in v {
        match TcpStream::connect_timeout(&a, Duration::from_secs(10)) {
            Ok(s) => return Ok(s),
            Err(x) => e = x.to_string(),
        }
    }
    Err(e)
}
/// 「[番地:]番号:行き先:番号」を、待つ所と行き先に分ける。番地を書かなければ 127.0.0.1 だけ
pub fn spec(s: &str) -> Option<(String, String)> {
    let mut v = Vec::new();
    let mut c = String::new();
    let mut b = false;
    for x in s.chars() {
        match x {
            '[' => b = true,
            ']' => b = false,
            ':' if !b => v.push(std::mem::take(&mut c)),
            x => c.push(x),
        }
    }
    v.push(c);
    let port = |s: &str| s.parse::<u16>().is_ok();
    let j = |h: &str, p: &str| {
        if h.contains(':') {
            format!("[{h}]:{p}")
        } else {
            format!("{h}:{p}")
        }
    };
    match &v[..] {
        [p, h, q] if port(p) && port(q) && !h.is_empty() => Some((j("127.0.0.1", p), j(h, q))),
        [a, p, h, q] if port(p) && port(q) && !h.is_empty() => Some((
            j(
                if a.is_empty() || a == "*" {
                    "0.0.0.0"
                } else {
                    a
                },
                p,
            ),
            j(h, q),
        )),
        _ => None,
    }
}
/// SOCKS5 の挨拶（合言葉なし・つなぐだけ）。行き先の名前は、向こう側で引く
fn socks5(s: &mut TcpStream) -> Option<String> {
    let mut b = [0u8; 2];
    s.read_exact(&mut b).ok()?;
    if b[0] != 5 {
        return None;
    }
    let mut v = vec![0; b[1] as usize];
    s.read_exact(&mut v).ok()?;
    if !v.contains(&0) {
        let _ = s.write_all(&[5, 255]);
        return None;
    }
    s.write_all(&[5, 0]).ok()?;
    let mut h = [0u8; 4];
    s.read_exact(&mut h).ok()?;
    let host = match h[3] {
        1 => {
            let mut a = [0u8; 4];
            s.read_exact(&mut a).ok()?;
            std::net::Ipv4Addr::from(a).to_string()
        }
        4 => {
            let mut a = [0u8; 16];
            s.read_exact(&mut a).ok()?;
            format!("[{}]", std::net::Ipv6Addr::from(a))
        }
        3 => {
            let mut n = [0u8; 1];
            s.read_exact(&mut n).ok()?;
            let mut a = vec![0; n[0] as usize];
            s.read_exact(&mut a).ok()?;
            String::from_utf8(a).ok()?
        }
        _ => return None,
    };
    let mut p = [0u8; 2];
    s.read_exact(&mut p).ok()?;
    if h[0] != 5 || h[1] != 1 {
        let _ = s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]);
        return None;
    }
    Some(format!("{host}:{}", u16::from_be_bytes(p)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn specs() {
        let f = |s: &str| spec(s).map(|x| format!("{} {}", x.0, x.1));
        for (a, b) in [
            ("8080:localhost:80", Some("127.0.0.1:8080 localhost:80")),
            ("*:8080:h:80", Some("0.0.0.0:8080 h:80")),
            ("192.0.2.5:1:h:2", Some("192.0.2.5:1 h:2")),
            ("1:[fe80::1]:2", Some("127.0.0.1:1 [fe80::1]:2")),
            ("8080", None),
            ("x:h:80", None),
            ("1:h:99999", None),
            ("1::2", None),
        ] {
            assert_eq!(f(a).as_deref(), b, "{a}")
        }
    }
}
