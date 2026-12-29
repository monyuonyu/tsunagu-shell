//! 決まった文字を、日本語変換を通さずにそのまま入れる。IBus（日本語入力の係）と直接話し、一時だけ自分が「入力の方法」になって文字を確定させる。終わったら、本人が使っていた物に戻す
use crate::dbus::{o, s, Bus, Msg, V};
use std::{
    io::{Error, Result},
    path::PathBuf,
    time::{Duration, Instant},
};
const IB: &str = "org.freedesktop.IBus";
const AT: &str = "/org/freedesktop/IBus";
const BASE: &str = "tsunagu-text";
/// 係のいる所。自分の環境か、係が書いておくファイルから
fn address() -> Result<String> {
    if let Ok(a) = std::env::var("IBUS_ADDRESS") {
        return Ok(a);
    }
    let id = std::fs::read_to_string("/etc/machine-id")?;
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join("ibus/bus");
    let mut l: Vec<_> = std::fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(id.trim()))
        .filter_map(|e| {
            Some((
                e.metadata().ok()?.modified().ok()?,
                std::fs::read_to_string(e.path()).ok()?,
            ))
        })
        .collect();
    l.sort();
    l.iter()
        .rev()
        .find_map(|(_, t)| {
            let g = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).map(str::to_owned);
            let pid = g("IBUS_DAEMON_PID=")?;
            PathBuf::from(format!("/proc/{pid}"))
                .exists()
                .then(|| g("IBUS_ADDRESS="))
                .flatten()
        })
        .ok_or_else(|| Error::other("日本語入力の係がいません"))
}
fn w(v: V) -> V {
    V::W(Box::new(v))
}
fn none() -> V {
    V::A("{sv}".into(), vec![])
}
/// IBus の決まりの形: (種類の名前, 付け足し, 中身…)
fn thing(name: &str, l: Vec<V>) -> V {
    V::R([vec![s(name), none()], l].concat())
}
fn text(t: &str) -> V {
    thing(
        "IBusText",
        vec![
            s(t),
            w(thing("IBusAttrList", vec![V::A("v".into(), vec![])])),
        ],
    )
}
pub struct Ime {
    bus: Bus,
    name: String,
    path: String,
    /// 係が、こちらを使い始めた
    on: bool,
    count: u32,
    prev: String,
    back: Option<Instant>,
}
impl Ime {
    pub fn new() -> Result<Ime> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let name = format!("{BASE}-{}-{n}", std::process::id());
        let mut i = Ime {
            bus: Bus::open(&address()?)?,
            path: String::new(),
            on: false,
            count: 0,
            prev: String::new(),
            back: None,
            name: name.clone(),
        };
        i.note();
        let e = thing(
            "IBusEngineDesc",
            [&name[..], "tsunagu", "", "", "", "", "", "default"]
                .iter()
                .map(|x| s(x))
                .chain([V::U(0)])
                .chain(["", "", "", "", "", "", "", ""].iter().map(|x| s(x)))
                .collect(),
        );
        let c = thing(
            "IBusComponent",
            [
                &format!("org.freedesktop.IBus.TsunaguText{}n{n}", std::process::id())[..],
                "tsunagu",
                "1",
                "",
                "",
                "",
                "",
                "",
            ]
            .iter()
            .map(|x| s(x))
            .chain([V::A("v".into(), vec![]), V::A("v".into(), vec![w(e)])])
            .collect(),
        );
        i.bus.call(IB, AT, IB, "RegisterComponent", vec![w(c)])?;
        Ok(i)
    }
    fn now(&mut self) -> Option<String> {
        let r = self
            .bus
            .call(
                IB,
                AT,
                "org.freedesktop.DBus.Properties",
                "Get",
                vec![s(IB), s("GlobalEngine")],
            )
            .ok()?;
        let v = r.body.first()?;
        let mut v = v;
        while let V::W(x) = v {
            v = x
        }
        v.list().get(2)?.text().map(str::to_owned)
    }
    /// いま本人が使っている物を覚える（文字の入口どうしは除く）
    fn note(&mut self) {
        if let Some(n) = self
            .now()
            .filter(|n| !n.starts_with(BASE) && n != "grd-text")
        {
            self.prev = n
        }
    }
    pub fn was(&self) -> &str {
        &self.prev
    }
    fn hear(&mut self, m: &Msg) {
        if m.kind != 1 {
            return;
        }
        let r = match (&m.face[..], &m.name[..]) {
            ("org.freedesktop.IBus.Factory", "CreateEngine") => {
                self.count += 1;
                self.path = format!("/org/freedesktop/IBus/Engine/{}", self.count);
                vec![o(&self.path.clone())]
            }
            ("org.freedesktop.IBus.Engine", n) => {
                match n {
                    "Enable" | "FocusIn" | "FocusInId" => self.on = m.path == self.path,
                    "Disable" | "Destroy" if m.path == self.path => self.on = false,
                    _ => (),
                }
                if n == "ProcessKeyEvent" {
                    vec![V::B(false)]
                } else {
                    vec![]
                }
            }
            ("org.freedesktop.DBus.Properties", "GetAll") => vec![none()],
            ("org.freedesktop.DBus.Properties", "Set") => vec![],
            ("org.freedesktop.DBus.Peer", "Ping") => vec![],
            _ => {
                let _ = self.bus.refuse(m, "ありません");
                return;
            }
        };
        let _ = self.bus.answer(m, r, &[]);
    }
    /// 係からの問い合わせに答える。使い終わって 1.5 秒たっていたら、本人の物に戻す。ときどき呼ぶ
    pub fn pump(&mut self, t: Duration) -> Result<()> {
        let mut t = t;
        while let Some(m) = self.bus.next(t)? {
            self.hear(&m);
            t = Duration::from_micros(100)
        }
        if self
            .back
            .is_some_and(|b| b.elapsed() > Duration::from_millis(1500))
        {
            self.back = None;
            self.restore()
        }
        Ok(())
    }
    fn until(&mut self, t: Duration, on: bool) -> Result<bool> {
        let end = Instant::now() + t;
        while self.on != on || !on {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            if let Some(m) = self.bus.next(left)? {
                self.hear(&m)
            }
        }
        Ok(self.on)
    }
    /// 文字を入れる。戻ったときには、次のキーを送ってよい。偽なら入れられなかった
    pub fn put(&mut self, t: &str) -> Result<bool> {
        if !self.on || self.back.is_none() {
            self.note();
            self.on = false;
            let n = self.name.clone();
            let me = self.bus.ask(IB, AT, IB, "SetGlobalEngine", vec![s(&n)])?;
            if !self.until(Duration::from_millis(1500), true)? {
                self.restore();
                return Ok(false);
            }
            let _ = me;
            self.until(Duration::from_millis(30), false)?;
        }
        let p = self.path.clone();
        self.bus.emit(
            &p,
            "org.freedesktop.IBus.Engine",
            "CommitText",
            vec![w(text(t))],
        )?;
        self.now();
        self.until(Duration::from_millis(40), false)?;
        self.back = Some(Instant::now());
        Ok(true)
    }
    fn restore(&mut self) {
        if !self.prev.is_empty() {
            let p = self.prev.clone();
            let _ = self.bus.ask(IB, AT, IB, "SetGlobalEngine", vec![s(&p)]);
        }
    }
}
/// 名乗った線が切れると、係は使っていた物を忘れることがある。切れたあとで、別の線から戻す
impl Drop for Ime {
    fn drop(&mut self) {
        self.restore();
        let _ = self.until(Duration::from_millis(60), false);
        let p = std::mem::take(&mut self.prev);
        if p.is_empty() {
            return;
        }
        let j = std::thread::spawn(move || {
            for _ in 0..3 {
                std::thread::sleep(Duration::from_millis(400));
                if let Ok(mut b) = address().and_then(|a| Bus::open(&a)) {
                    let _ = b.call(IB, AT, IB, "SetGlobalEngine", vec![s(&p)]);
                }
            }
        });
        let mut l = LAST.lock().unwrap();
        l.retain(|j| !j.is_finished());
        l.push(j)
    }
}
static LAST: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(vec![]);
/// 戻し終わるまで待つ（試験用。プログラムを終える前に）
pub fn settle() {
    for j in std::mem::take(&mut *LAST.lock().unwrap()) {
        let _ = j.join();
    }
}
