//! GNOME（Mutter）に、画面を流してもらい、マウス・キー・クリップボードを頼む。dbus.rs の上に乗る。見ている線 1 つにつき 1 つ起こし、捨てると終わる
use crate::dbus::{calm, s, table, Bus, Msg, V};
use std::{
    io::{Error, Read, Result, Write},
    path::PathBuf,
    time::Duration,
};
use tsunagu_net::{place as pane, Pane, ALL};
const RD: &str = "org.gnome.Mutter.RemoteDesktop";
const SC: &str = "org.gnome.Mutter.ScreenCast";
const DC: &str = "org.gnome.Mutter.DisplayConfig";
const RS: &str = "org.gnome.Mutter.RemoteDesktop.Session";
const MAX: u64 = 48 << 20;
pub const TEXT: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub const URIS: &str = "text/uri-list";
pub const PNG: &str = "image/png";
const COPIED: &str = "x-special/gnome-copied-files";
/// 送られて来るキーの番号（Windows の並び）→ X の字の番号
pub fn keysym(k: u16) -> Option<u32> {
    Some(match k {
        48..=57 => k as u32,
        65..=90 => k as u32 + 32,
        96..=105 => 0xffb0 + k as u32 - 96,
        112..=123 => 0xffbe + k as u32 - 112,
        _ => {
            const T: [(u16, u32); 48] = [
                (8, 0xff08),
                (9, 0xff09),
                (13, 0xff0d),
                (16, 0xffe1),
                (17, 0xffe3),
                (18, 0xffe9),
                (19, 0xff13),
                (20, 0xffe5),
                (25, 0xff2a),
                (27, 0xff1b),
                (28, 0xff23),
                (29, 0xff22),
                (32, 0x20),
                (33, 0xff55),
                (34, 0xff56),
                (35, 0xff57),
                (36, 0xff50),
                (37, 0xff51),
                (38, 0xff52),
                (39, 0xff53),
                (40, 0xff54),
                (44, 0xff61),
                (45, 0xff63),
                (46, 0xffff),
                (91, 0xffeb),
                (92, 0xffec),
                (93, 0xff67),
                (106, 0xffaa),
                (107, 0xffab),
                (109, 0xffad),
                (110, 0xffae),
                (111, 0xffaf),
                (186, 0x3a),
                (187, 0x3b),
                (188, 0x2c),
                (189, 0x2d),
                (190, 0x2e),
                (191, 0x2f),
                (192, 0x40),
                (219, 0x5b),
                (220, 0x5c),
                (221, 0x5d),
                (222, 0x5e),
                (226, 0x5c),
                (242, 0xff27),
                (243, 0xff2a),
                (244, 0xff2a),
                (240, 0xff30),
            ];
            return T.iter().find(|x| x.0 == k).map(|x| x.1);
        }
    })
}
/// クリップボードにある物
#[derive(Debug, PartialEq, Clone)]
pub enum Clip {
    Text(String),
    Files(Vec<PathBuf>),
    Image(Vec<u8>),
    Other,
    None,
}
pub struct Room {
    bus: Bus,
    rd: String,
    /// 画面の流れの名前と、PipeWire での番号（知らせが来てから）
    pub stream: String,
    pub node: Option<u32>,
    kinds: Vec<String>,
    mine: Option<Vec<(String, Vec<u8>)>>,
    /// ほかの物が持ち主になるたびに増える（自分が入れたときは数えない）
    pub turn: u64,
    /// 貼り付けを書いている糸（番号・終わりの知らせ・始めた時）
    busy: Vec<(u32, std::sync::mpsc::Receiver<bool>, std::time::Instant)>,
    /// GNOME が会話を閉じた（画面に鍵がかかったなど）
    pub shut: bool,
    /// 画面の一覧と、いま流している番号。moved は、つなぎ方が変わった
    pub panes: Vec<Pane>,
    pub names: Vec<String>,
    pub now: u8,
    pub moved: bool,
}
/// つながっている画面（コネクターの名前と場所）。場所と大きさは、GNOME が並べている座標（論理の大きさ）
fn state(b: &mut Bus) -> Result<Vec<(String, Pane)>> {
    let st = b.call(
        DC,
        "/org/gnome/Mutter/DisplayConfig",
        DC,
        "GetCurrentState",
        vec![],
    )?;
    let real = |v: &V| match v {
        V::D(d) => *d,
        v => v.num().unwrap_or(1) as f64,
    };
    let physical = st
        .body
        .get(3)
        .and_then(|p| p.get("layout-mode"))
        .and_then(V::num)
        == Some(2);
    let size =
        |c: &str| -> Option<(f64, f64)> {
            let m = st.body.get(1)?.list().iter().find(|m| {
                m.list()
                    .first()
                    .and_then(|i| i.list().first())
                    .and_then(V::text)
                    == Some(c)
            })?;
            let o =
                m.list().get(1)?.list().iter().find(|o| {
                    o.list().last().and_then(|p| p.get("is-current")) == Some(&V::B(true))
                })?;
            Some((
                o.list().get(1)?.num()? as f64,
                o.list().get(2)?.num()? as f64,
            ))
        };
    let mut v: Vec<(String, Pane)> = st.body.get(2).map(|l| l.list().iter().filter_map(|m| { let m = m.list(); let c = m.get(5)?.list().first()?.list().first()?.text()?; let (w, h) = size(c).unwrap_or_default();      /* 大きさが読めなくても、見せるのはやめない */ let k = if physical { 1.0 } else { real(m.get(2)?).max(0.1) }; let (w, h) = if m.get(3)?.num()? % 2 == 1 { (h, w) } else { (w, h) }; Some((c.to_owned(), Pane { x: m.first()?.num()? as i32, y: m.get(1)?.num()? as i32, w: (w / k).round() as u32, h: (h / k).round() as u32, main: m.get(4)? == &V::B(true) })) }).collect()).unwrap_or_default();
    v.sort_by_key(|p| (p.1.x, p.1.y));
    Ok(v)
}
impl Room {
    pub fn new() -> Result<Room> {
        Room::on("")
    }
    /// pick は見せる画面の名前（crate::called）
    pub fn on(pick: &str) -> Result<Room> {
        let mut b = Bus::session()?;
        let path = |m: &Msg| {
            m.body
                .first()
                .and_then(V::text)
                .map(str::to_owned)
                .ok_or_else(|| Error::other("返事の形が違います"))
        };
        let rd = path(&b.call(
            RD,
            "/org/gnome/Mutter/RemoteDesktop",
            RD,
            "CreateSession",
            vec![],
        )?)?;
        let id = b.call(
            RD,
            &rd,
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![s(RS), s("SessionId")],
        )?;
        let id = id.body.first().and_then(V::text).unwrap_or("").to_owned();
        let sc = path(&b.call(
            SC,
            "/org/gnome/Mutter/ScreenCast",
            SC,
            "CreateSession",
            vec![table(vec![("remote-desktop-session-id", s(&id))])],
        )?)?;
        b.want(&format!(
            "type='signal',sender='{DC}',member='MonitorsChanged'"
        ))?;
        let mut l = state(&mut b)?;
        for _ in 0..20 {
            if !l.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            l = state(&mut b)?
        }
        if l.is_empty() {
            return Err(Error::other("画面がつながっていません"));
        }
        let panes: Vec<Pane> = l.iter().map(|p| p.1.clone()).collect();
        let names: Vec<String> = l.iter().map(|p| p.0.clone()).collect();
        let (now, (x, y, w, h)) = pane(crate::whose(pick, &names), &panes);
        let how = || table(vec![("cursor-mode", V::U(1))]);
        let (kind, args) = if now == ALL {
            (
                "RecordArea",
                vec![V::I(x), V::I(y), V::I(w as i32), V::I(h as i32), how()],
            )
        } else {
            ("RecordMonitor", vec![s(&l[now as usize].0), how()])
        };
        let stream = path(&b.call(SC, &sc, "org.gnome.Mutter.ScreenCast.Session", kind, args)?)?;
        b.want(&format!("type='signal',sender='{SC}',path='{stream}'"))?;
        b.want(&format!("type='signal',path='{rd}'"))?;
        b.call(RD, &rd, RS, "Start", vec![])?;
        let mut r = Room {
            bus: b,
            rd,
            stream,
            node: None,
            kinds: vec![],
            mine: None,
            turn: 0,
            busy: vec![],
            shut: false,
            panes,
            names,
            now,
            moved: false,
        };
        let _ = r.ask("EnableClipboard", vec![table(vec![])]);
        r.pump(Duration::from_millis(1))?;
        Ok(r)
    }
    /// 自分が入れた物が、まだクリップボードにあるか
    pub fn owns(&self) -> bool {
        self.mine.is_some()
    }
    /// 画面のつなぎ方・並べ方が、本当に変わったか（知らせは、同じでも来ることがある）
    pub fn changed(&mut self) -> bool {
        if !std::mem::take(&mut self.moved) {
            return false;
        }
        match state(&mut self.bus) {
            Ok(l) => l
                .iter()
                .map(|p| (&p.0, &p.1))
                .ne(self.names.iter().zip(&self.panes)),
            Err(_) => true,
        }
    }
    fn ask(&mut self, m: &str, v: Vec<V>) -> Result<Msg> {
        let rd = self.rd.clone();
        self.bus.call(RD, &rd, RS, m, v)
    }
    fn tell(&mut self, m: &str, v: Vec<V>) {
        let rd = self.rd.clone();
        if self.bus.tell(RD, &rd, RS, m, v).is_err() {
            self.shut = true
        }
    }
    /// 来ている知らせを片づける。t は、1 つも無いときに待つ長さ
    pub fn pump(&mut self, t: Duration) -> Result<()> {
        let mut t = t;
        while let Some(m) = self.bus.next(t)? {
            t = Duration::ZERO.max(Duration::from_micros(100));
            match &m.name[..] {
                "PipeWireStreamAdded" if m.path == self.stream => {
                    self.node = m.body.first().and_then(V::num).map(|n| n as u32)
                }
                "Closed" if m.path == self.rd => self.shut = true,
                "MonitorsChanged" => self.moved = true,
                "SelectionOwnerChanged" => {
                    let d = m.body.first();
                    let own = d.and_then(|d| d.get("session-is-owner")).and_then(V::num) == Some(1);
                    self.kinds = d
                        .and_then(|d| d.get("mime-types"))
                        .map(|k| match k {
                            V::R(l) => l.first().map_or(vec![], |l| l.list().to_vec()),
                            v => v.list().to_vec(),
                        })
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|k| k.text().map(str::to_owned))
                        .collect();
                    if !own {
                        self.turn += 1;
                        self.mine = None
                    }
                }
                "SelectionTransfer" => {
                    if let [k, n] = &m.body[..] {
                        let (k, n) = (
                            k.text().unwrap_or("").to_owned(),
                            n.num().unwrap_or(0) as u32,
                        );
                        self.give(&k, n)
                    }
                }
                _ => (),
            }
        }
        let mut i = 0;
        while i < self.busy.len() {
            use std::sync::mpsc::TryRecvError::*;
            let ok = match self.busy[i].1.try_recv() {
                Ok(ok) => ok,
                Err(Empty) if self.busy[i].2.elapsed() < Duration::from_secs(20) => {
                    i += 1;
                    continue;
                }
                _ => false,
            };
            let (n, ..) = self.busy.remove(i);
            self.tell("SelectionWriteDone", vec![V::U(n), V::B(ok)])
        }
        Ok(())
    }
    /// だれかが貼り付けた。覚えている物を渡す（受け取るのが遅い相手を待たないよう、別の糸で書く）
    fn give(&mut self, kind: &str, n: u32) {
        let d = self
            .mine
            .as_ref()
            .and_then(|m| m.iter().find(|x| x.0 == kind))
            .map(|x| x.1.clone());
        let Ok(mut r) = self.ask("SelectionWrite", vec![V::U(n)]) else {
            return;
        };
        if let (Some(f), Some(d)) = (r.fds.pop(), d) {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(calm(f).write_all(&d).is_ok());
            });
            self.busy.push((n, rx, std::time::Instant::now()))
        } else {
            self.tell("SelectionWriteDone", vec![V::U(n), V::B(false)])
        }
    }
    /// ここまでに頼んだ操作を、GNOME が全部済ませるまで待つ（返事は頼んだ順に来る）
    pub fn sync(&mut self) -> Result<()> {
        let rd = self.rd.clone();
        self.bus
            .call(
                RD,
                &rd,
                "org.freedesktop.DBus.Properties",
                "Get",
                vec![s(RS), s("SessionId")],
            )
            .map(|_| ())
    }
    pub fn point(&mut self, x: u16, y: u16) {
        let p = self.stream.clone();
        self.tell(
            "NotifyPointerMotionAbsolute",
            vec![s(&p), V::D(x as f64), V::D(y as f64)],
        )
    }
    pub fn nudge(&mut self, x: i16, y: i16) {
        self.tell(
            "NotifyPointerMotionRelative",
            vec![V::D(x as f64), V::D(y as f64)],
        )
    }
    /// 0 左・1 右・2 真ん中
    pub fn button(&mut self, b: u8, d: bool) {
        if let Some(c) = [0x110, 0x111, 0x112].get(b as usize) {
            self.tell("NotifyPointerButton", vec![V::I(*c), V::B(d)])
        }
    }
    pub fn wheel(&mut self, x: i16, y: i16) {
        self.tell(
            "NotifyPointerAxis",
            vec![V::D(-(x as f64) / 8.0), V::D(-(y as f64) / 8.0), V::U(0)],
        )
    }
    pub fn key(&mut self, k: u16, d: bool) {
        if let Some(c) = keysym(k) {
            self.tell("NotifyKeyboardKeysym", vec![V::U(c), V::B(d)])
        }
    }
    /// 1 字ずつ、字の番号で打つ（日本語入力の係がいないとき）
    pub fn spell(&mut self, t: &str) {
        for c in t.chars() {
            let c = c as u32;
            let k = if (0x20..0x7f).contains(&c) {
                c
            } else {
                0x100_0000 + c
            };
            for d in [true, false] {
                self.tell("NotifyKeyboardKeysym", vec![V::U(k), V::B(d)])
            }
        }
    }
    fn hold(&mut self, d: Vec<(&str, Vec<u8>)>) -> bool {
        self.mine = Some(d.iter().map(|(k, v)| (k.to_string(), v.clone())).collect());
        let k = V::A("s".into(), d.iter().map(|x| s(x.0)).collect());
        let ok = self
            .ask("SetSelection", vec![table(vec![("mime-types", k)])])
            .is_ok();
        if !ok {
            self.mine = None
        }
        ok
    }
    pub fn put(&mut self, c: &Clip) -> bool {
        match c {
            Clip::Text(t) => self.hold(TEXT.iter().map(|k| (*k, t.as_bytes().to_vec())).collect()),
            Clip::Image(p) => self.hold(vec![(PNG, p.clone())]),
            Clip::Files(v) => {
                let u: Vec<String> = v
                    .iter()
                    .map(|p| {
                        format!(
                            "file://{}",
                            quote(std::os::unix::ffi::OsStrExt::as_bytes(p.as_os_str()))
                        )
                    })
                    .collect();
                self.hold(vec![
                    (
                        URIS,
                        u.iter()
                            .map(|x| format!("{x}\r\n"))
                            .collect::<String>()
                            .into_bytes(),
                    ),
                    (COPIED, format!("copy\n{}", u.join("\n")).into_bytes()),
                    (
                        TEXT[0],
                        v.iter()
                            .map(|p| p.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("\n")
                            .into_bytes(),
                    ),
                ])
            }
            _ => false,
        }
    }
    /// 1 つの種類を読み始める。読むのは別の糸（渡す側が固まっていても、操作は止まらない）
    fn read(&mut self, k: &str) -> Option<std::sync::mpsc::Receiver<Option<Vec<u8>>>> {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(m) = &self.mine {
            let _ = tx.send(m.iter().find(|x| x.0 == k).map(|x| x.1.clone()));
            return Some(rx);
        }
        let f = self.ask("SelectionRead", vec![s(k)]).ok()?.fds.pop()?;
        std::thread::spawn(move || {
            let mut d = vec![];
            let r = calm(f).take(MAX + 1).read_to_end(&mut d);
            let _ = tx.send(r.ok().filter(|n| *n as u64 <= MAX).map(|_| d));
        });
        Some(rx)
    }
    /// いまの中身を、読み終わったら f に渡す（5 秒であきらめる）
    pub fn take_to(&mut self, f: impl FnOnce(Clip) + Send + 'static) {
        for _ in 0..20 {
            if self.turn > 0 || self.mine.is_some() {
                break;
            }
            if self.pump(Duration::from_millis(50)).is_err() {
                return f(Clip::Other);
            }
        }
        if self.turn == 0 && self.mine.is_none() {
            return f(Clip::Other);
        }
        let has = |k: &[String], x: &str| k.iter().any(|y| y == x);
        let k = self.kinds.clone();
        if k.is_empty() && self.mine.is_none() {
            return f(Clip::None);
        }
        let kind = if has(&k, URIS) {
            URIS
        } else if let Some(t) = TEXT.iter().find(|t| has(&k, t)) {
            t
        } else if has(&k, PNG) {
            PNG
        } else {
            return f(Clip::Other);
        };
        let Some(rx) = self.read(kind) else {
            return f(Clip::None);
        };
        let then = move |d: Option<Vec<u8>>| match d {
            None => Clip::None,
            Some(d) if kind == URIS => {
                let v: Vec<PathBuf> = d.split(|b| *b == b'\n').filter_map(place).collect();
                if v.is_empty() {
                    Clip::Other
                } else {
                    Clip::Files(v)
                }
            }
            Some(d) if kind == PNG => Clip::Image(d),
            Some(d) => Clip::Text(String::from_utf8_lossy(&d).into_owned()),
        };
        std::thread::spawn(move || f(then(rx.recv_timeout(Duration::from_secs(5)).ok().flatten())));
    }
    /// いまの中身（待つ形）
    pub fn take(&mut self) -> Clip {
        let (tx, rx) = std::sync::mpsc::channel();
        self.take_to(move |c| {
            let _ = tx.send(c);
        });
        rx.recv_timeout(Duration::from_secs(6))
            .unwrap_or(Clip::Other)
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        let _ = self.ask("Stop", vec![]);
    }
}
/// 「file:///場所」「file://この機械/場所」「file:/場所」の 1 行 → 場所。名前の字の形は問わない
fn place(l: &[u8]) -> Option<PathBuf> {
    let l = std::str::from_utf8(l).ok()?.trim().strip_prefix("file:")?;
    let p = match l.strip_prefix("//") {
        Some(r) => &r[r.find('/')?..],
        None => l,
    };
    p.starts_with('/').then(|| {
        PathBuf::from(
            <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(unescape(p)),
        )
    })
}
/// %E6 のような書き方を戻す
pub fn unescape(t: &str) -> Vec<u8> {
    let b = t.as_bytes();
    let (mut v, mut i) = (vec![], 0);
    while i < b.len() {
        match (
            b[i],
            t.get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok()),
        ) {
            (b'%', Some(c)) => {
                v.push(c);
                i += 3
            }
            _ => {
                v.push(b[i]);
                i += 1
            }
        }
    }
    v
}
pub fn quote(t: &[u8]) -> String {
    t.iter()
        .copied()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_keys() {
        for t in ["/a/日本 語#1%.txt", "%zz%4"] {
            assert_eq!(unescape(&quote(t.as_bytes())), t.as_bytes())
        }
        for (a, b) in [
            ("file:///a%20b\r", Some("/a b")),
            ("file://host/x", Some("/x")),
            ("file:/y", Some("/y")),
            ("http://a/b", None),
            ("file://", None),
        ] {
            assert_eq!(place(a.as_bytes()), b.map(PathBuf::from), "{a}")
        }
        assert_eq!(
            [
                keysym(65),
                keysym(13),
                keysym(112),
                keysym(105),
                keysym(187),
                keysym(7)
            ],
            [
                Some(0x61),
                Some(0xff0d),
                Some(0xffbe),
                Some(0xffb9),
                Some(0x3b),
                None
            ]
        );
    }
}
