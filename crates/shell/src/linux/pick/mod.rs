//! Linux の、相手の一覧の窓。押すと、その機械の画面を別の窓（tsh --view）で開く。字も形も自分で描く
//! 欄に打てるのは英数字。日本語の名前は貼り付ける（日本語の変換は、窓の部品を使わないと受け取れないため）
mod draw;
mod form;
use crate::E;
use draw::*;
use form::Form;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tsunagu_host::{
    face::{Board, Face, Shape},
    x::*,
};
#[derive(Clone)]
struct Row {
    name: String,
    at: String,
    on: Option<bool>,
    /// 開いている窓の数
    open: usize,
}
#[derive(Default)]
struct Table {
    rows: Vec<Row>,
    sel: usize,
    hot: Hit,
    off: f32,
    msg: String,
    new: bool,
    /// 相手を足す画面を出しているとき
    form: Option<Form>,
    /// 設定（この機械を見せる相手の登録）を出しているとき。見出しの並び
    set: Option<Vec<&'static str>>,
    /// Delete を 1 回押した相手
    gone: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum Hit {
    #[default]
    No,
    Card(usize),
    Add,
    Set,
    Job(usize),
    Copy,
    Field(usize),
    Back,
    Done,
}
/// 相手が待っているかを、つなぐ所までだけ試す
fn probe(t: &Arc<Mutex<Table>>) {
    for r in t.lock().unwrap().rows.clone() {
        let t = t.clone();
        std::thread::spawn(move || {
            use std::net::ToSocketAddrs;
            let on = r.at.to_socket_addrs().ok().is_some_and(|mut a| {
                a.any(|a| {
                    std::net::TcpStream::connect_timeout(&a, Duration::from_millis(1500)).is_ok()
                })
            });
            let mut g = t.lock().unwrap();
            if let Some(x) = g.rows.iter_mut().find(|x| x.name == r.name && x.at == r.at) {
                if x.on != Some(on) {
                    x.on = Some(on);
                    g.new = true
                }
            }
        });
    }
}
/// 登録が変わっていたら読み直す（窓を出したまま tsh --screen で足しても出る）
fn fill(dir: &Path, t: &Mutex<Table>) {
    let v = match crate::cards(dir) {
        Ok(v) => v,
        Err(e) => {
            let mut t = t.lock().unwrap();
            let m = format!("一覧を読めません\n{e}");
            if t.msg != m {
                t.msg = m;
                t.new = true
            }
            return;
        }
    };
    let mut t = t.lock().unwrap();
    if v.len() == t.rows.len()
        && v.iter()
            .zip(&t.rows)
            .all(|(a, b)| a.0 == b.name && a.1 == b.at)
    {
        return;
    }
    let old = std::mem::take(&mut t.rows);
    t.rows = v
        .into_iter()
        .map(|x| {
            let o = old.iter().find(|o| o.name == x.0);
            Row {
                on: o.filter(|o| o.at == x.1).and_then(|o| o.on),
                open: o.map_or(0, |o| o.open),
                name: x.0,
                at: x.1,
            }
        })
        .collect();
    t.sel = t.sel.min(t.rows.len().saturating_sub(1));
    t.hot = Hit::No;
    t.new = true
}
fn roll(t: &mut Table, h: f32, n: f32) {
    let max = (t.rows.len() as f32 * (CARD + GAP) - GAP - (h - TOP - foot(t))).max(0.0);
    let v = (t.off + n).clamp(0.0, max);
    if v != t.off {
        t.off = v;
        t.new = true
    }
}
/// 選んだ相手が見えるように送る
fn show(t: &mut Table, h: f32) {
    let y = t.sel as f32 * (CARD + GAP);
    let room = h - TOP - foot(t);
    let n = if y < t.off {
        y - t.off
    } else if y + CARD > t.off + room {
        y + CARD - t.off - room
    } else {
        0.0
    };
    roll(t, h, n)
}
fn open(dir: &Path, t: &mut Table) {
    t.hot = Hit::No;
    match crate::identity(dir) {
        Ok(i) => {
            t.form = Some(Form {
                mine: crate::key_line(&i, &crate::host()),
                ..Default::default()
            })
        }
        Err(e) => t.msg = format!("相手を追加\n{e}"),
    }
}
fn shut(t: &mut Table) {
    t.form = None;
    t.set = None;
    t.hot = Hit::No;
    t.new = true
}
fn done(dir: &Path, all: &Arc<Mutex<Table>>, t: &mut Table, h: f32) {
    let Some(f) = &mut t.form else { return };
    let [n, at, key] = f.v.clone().map(|v| v.trim().to_owned());
    for (i, (v, m)) in [
        (&n, "名前を入れてください"),
        (&at, "番地を入れてください"),
        (&key, "相手の鍵を入れてください"),
    ]
    .into_iter()
    .enumerate()
    {
        if v.is_empty() {
            f.go(i);
            return f.say(m, true);
        }
    }
    let at = crate::spell(&at, 7411);
    match crate::note(dir, &n, &at, &key) {
        Ok(()) => {
            shut(t);
            t.msg.clear();
            let (d, a) = (dir.to_owned(), all.clone());
            std::thread::spawn(move || {
                fill(&d, &a);
                {
                    let mut g = a.lock().unwrap();
                    if let Some(i) = g.rows.iter().position(|r| r.name == n) {
                        g.sel = i;
                        show(&mut g, h);
                        g.new = true
                    }
                }
                probe(&a)
            });
        }
        Err(e) => f.say(&e.to_string(), true),
    }
}
type R<T> = Result<T, E>;
const NAMES: [&str; 10] = [
    "WM_PROTOCOLS",
    "WM_DELETE_WINDOW",
    "_NET_WM_NAME",
    "UTF8_STRING",
    "_NET_WM_PID",
    "CLIPBOARD",
    "TARGETS",
    "TSH_CLIP",
    "text/plain;charset=utf-8",
    "_NET_WM_ICON",
];
/// 出している窓
struct List<'a> {
    dir: &'a Path,
    o: UnixStream,
    ear: Ear,
    later: Later,
    win: u32,
    /// NAMES の番号
    a: [u32; 10],
    keys: Keys,
    /// 1 回に送れるバイト数
    max: usize,
    depth: u8,
    size: (usize, usize),
    /// 拡大
    k: f32,
    f: Face,
    b: Face,
    t: Arc<Mutex<Table>>,
    /// 開いた窓（相手の名前と、その tsh --view）
    kids: Vec<(String, Child)>,
    me: std::path::PathBuf,
    /// コピーした、この機械の鍵
    mine: String,
}
pub fn run(dir: &Path) -> R<i32> {
    let mut l = List::new(dir)?;
    let t = l.t.clone();
    fill(dir, &t);
    probe(&t);
    let mut beat = Instant::now();
    loop {
        l.reap();
        if beat.elapsed() > Duration::from_secs(8) {
            beat = Instant::now();
            fill(dir, &t);
            probe(&t)
        }
        l.paint()?;
        let e = match l.later.pop_front() {
            Some(e) => e,
            None => match l.ear.next(Duration::from_millis(150))? {
                Some(e) => e,
                None => continue,
            },
        };
        if l.event(&e)? {
            return Ok(0);
        }
    }
}
impl<'a> List<'a> {
    fn new(dir: &'a Path) -> R<Self> {
        let f = Face::find(false).ok_or("日本語の字（フォント）が見つからないか、読めない形なので、一覧の窓を出せません。IPA フォントか Noto Sans CJK（可変でない版）を入れてください。tsh --view 名前 なら、このままでも開けます")?;
        let b = Face::find(true).ok_or("字を読めません")?;
        let (mut o, s) = link()?;
        let mut ear = Ear {
            s: o.try_clone()?,
            b: vec![],
        };
        let mut later = Later::new();
        let (win, vn) = (g4(&s, 4), g2(&s, 16));
        let scr = 32 + vn.div_ceil(4) * 4 + s[21] as usize * 8;
        let (root, sw, sh) = (g4(&s, scr), g2(&s, scr + 20), g2(&s, scr + 22));
        let visual = true_color(&s, scr)
            .ok_or("この机の色の数には対応していません（24 ビットの色が要ります）")?;
        let a = atoms(&mut o, &mut ear, &mut later, &NAMES)?;
        let keys = Keys::ask(&mut o, &mut ear, &mut later, &s)?;
        // 字の大きさの設定（Xft.dpi）に合わせる
        o.write_all(&ask(20, 0, &[root, 23, 31, 0, 1 << 16], &[]))?;
        let r = ear.reply(&mut later)?;
        let r = String::from_utf8_lossy(&r[32..(32 + g4(&r, 16) as usize).min(r.len())]);
        let k = r
            .lines()
            .find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f32>().ok())
            .map_or(1.0, |d| (d / 96.0).clamp(1.0, 4.0));
        let size = ((440.0 * k) as usize, (520.0 * k) as usize);
        let at = [
            sw.saturating_sub(size.0) / 2,
            sh.saturating_sub(size.1) / 2,
            size.0,
            size.1,
        ];
        o.write_all(&window(win, win + 7, root, visual, at, BG, 0x2_806d))?;
        o.write_all(&ask(55, 0, &[win + 1, win, 0], &[]))?;
        let mut l = List {
            dir,
            o,
            ear,
            later,
            win,
            a,
            keys,
            max: g2(&s, 18) * 4,
            depth: 24,
            size,
            k,
            f,
            b,
            t: Arc::new(Mutex::new(Table::default())),
            kids: vec![],
            me: std::env::current_exe()?,
            mine: String::new(),
        };
        l.dress()?;
        Ok(l)
    }
    fn send(&mut self, op: u8, d: u8, v: &[u32], x: &[u8]) -> std::io::Result<()> {
        self.o.write_all(&ask(op, d, v, x))
    }
    fn prop(&mut self, who: u32, p: u32, t: u32, f: u8, d: &[u8]) -> std::io::Result<()> {
        let n = (d.len() / (f as usize / 8)) as u32;
        self.send(18, 0, &[who, p, t, f as u32, n], d)
    }
    /// 題名・絵・いちばん小さい大きさを付けて、窓を出す
    fn dress(&mut self) -> std::io::Result<()> {
        let (a, win) = (self.a, self.win);
        self.prop(win, a[0], 4, 32, &a[1].to_le_bytes())?;
        self.prop(win, a[2], a[3], 8, "画面を開く（tsh）".as_bytes())?;
        self.prop(win, 67, 31, 8, b"tsh-list\0tsh\0")?;
        self.prop(win, a[4], 6, 32, &std::process::id().to_le_bytes())?;
        if let Some(d) = crate::x11::badge() {
            self.prop(win, a[9], 6, 32, &d)?
        }
        let mut hint = vec![0u8; 72];
        hint[0] = 0x10;
        for i in [20, 24] {
            hint[i..i + 4].copy_from_slice(&((360.0 * self.k) as u32).to_le_bytes())
        }
        self.prop(win, 40, 41, 32, &hint)?;
        self.send(8, 0, &[win], &[])?;
        // 押せる所では、手の形に（昔からある矢印の字の 60 番）
        self.send(45, 0, &[win + 2, 6], b"cursor")?;
        let mut v = ask(94, 0, &[win + 3, win + 2, win + 2], &[]);
        for c in [60, 61, 0, 0, 0, 0xffff, 0xffff, 0xffff] {
            v.extend(w2(c))
        }
        v[2] = 8;
        self.o.write_all(&v)
    }
    /// 閉じた窓を片づけ、うまくいかなかったら、わけを下に出す
    fn reap(&mut self) {
        let mut i = 0;
        while i < self.kids.len() {
            let Ok(Some(c)) = self.kids[i].1.try_wait() else {
                i += 1;
                continue;
            };
            let (n, mut p) = self.kids.remove(i);
            let mut e = String::new();
            if let Some(s) = &mut p.stderr {
                let _ = s.take(4000).read_to_string(&mut e);
            }
            let mut g = self.t.lock().unwrap();
            if let Some(r) = g.rows.iter_mut().find(|r| r.name == n) {
                r.open = r.open.saturating_sub(1)
            }
            if !c.success() {
                let e = e
                    .lines()
                    .rfind(|l| !l.trim().is_empty())
                    .unwrap_or("開けませんでした")
                    .trim_start_matches("tsh: ");
                g.msg = format!("{n}\n{e}")
            }
            g.new = true
        }
    }
    /// 変わっていれば描き直す
    fn paint(&mut self) -> std::io::Result<()> {
        let mut g = self.t.lock().unwrap();
        if !self.later.is_empty() || !std::mem::take(&mut g.new) {
            return Ok(());
        }
        let d = draw(&g, self.size, self.k, &self.f, &self.b);
        drop(g);
        let line = d.w * 4;
        let rows = ((self.max - 24).min(190_000) / line).max(1);
        for (i, c) in d.px.chunks(rows * line).enumerate() {
            let (n, y) = (c.len() / line, i * rows);
            let size = (d.w | n << 16) as u32;
            let (win, z) = (self.win, (self.depth as u32) << 8);
            self.send(72, 2, &[win, win + 1, size, (y << 16) as u32, z], c)?
        }
        Ok(())
    }
    /// 知らせを 1 つ。true なら窓を閉じる
    fn event(&mut self, e: &[u8]) -> std::io::Result<bool> {
        let h = self.size.1 as f32 / self.k;
        let t = self.t.clone();
        let mut g = t.lock().unwrap();
        match e[0] & 127 {
            12 => g.new = true,
            22 => {
                let n = (g2(e, 20).max(1), g2(e, 22).max(1));
                if n != self.size {
                    self.size = n;
                    g.new = true;
                    roll(&mut g, n.1 as f32 / self.k, 0.0)
                }
            }
            33 if g4(e, 12) == self.a[1] => return Ok(true),
            17 => return Ok(true),
            6 => {
                let n = hit(&g, self.size, self.k, e);
                self.over(&mut g, n)?
            }
            8 => self.over(&mut g, Hit::No)?,
            4 if e[1] == 4 => roll(&mut g, h, -CARD),
            4 if e[1] == 5 => roll(&mut g, h, CARD),
            5 if e[1] == 1 => self.press(&mut g, h, e)?,
            // 貼り付け: 頼んだ物が届いたら読み出し、いまの欄に入れる。31 が知らせ、1 が中身
            31 if g4(e, 20) != 0 => self.send(20, 1, &[self.win, self.a[7], 0, 0, 4096], &[])?,
            1 if e[1] == 8 => {
                if let Some(f) = &mut g.form {
                    let n = (g4(e, 16) as usize).min(e.len() - 32);
                    f.put(&String::from_utf8_lossy(&e[32..32 + n]));
                    f.said.clear();
                    g.new = true
                }
            }
            30 => self.offer(e)?,
            2 if g.set.is_some() => {
                if e[1] == 9 {
                    shut(&mut g)
                }
            }
            2 if g.form.is_some() => self.typed(&mut g, h, e)?,
            2 if e[1] == 119 => {
                if let Some(n) = delete(&mut g) {
                    g.msg = crate::forget(self.dir, &n)
                        .map_or_else(|e| format!("{n}\n消せません（{e}）"), |_| String::new());
                    drop(g);
                    fill(self.dir, &t);
                    g = t.lock().unwrap()
                }
                g.new = true;
                show(&mut g, h)
            }
            2 => return Ok(self.key(&mut g, h, e[1])),
            _ => (),
        }
        Ok(false)
    }
    /// 矢印の下にある物が変わったら、色と矢印の形を変える
    fn over(&mut self, g: &mut Table, n: Hit) -> std::io::Result<()> {
        if n == g.hot {
            return Ok(());
        }
        g.hot = n;
        g.new = true;
        let hand = !matches!(n, Hit::No | Hit::Field(_));
        let c = if hand { self.win + 3 } else { 0 };
        self.send(2, 0, &[self.win, 1 << 14, c], &[])
    }
    fn press(&mut self, g: &mut Table, h: f32, e: &[u8]) -> std::io::Result<()> {
        g.new = true;
        match hit(g, self.size, self.k, e) {
            Hit::Card(i) => {
                g.sel = i;
                self.view(g, i)
            }
            Hit::Add => open(self.dir, g),
            Hit::Set => {
                g.set = Some(crate::chores().1.iter().map(|x| x.0).collect());
                g.hot = Hit::No
            }
            Hit::Job(i) => {
                if let Some(x) = crate::chores().1.get(i) {
                    let _ = Command::new(&self.me)
                        .arg("--desk")
                        .args(&x.1)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .map(|mut c| std::thread::spawn(move || c.wait()));
                }
            }
            Hit::Back => shut(g),
            Hit::Done => done(self.dir, &self.t, g, h),
            Hit::Field(i) => {
                if let Some(f) = &mut g.form {
                    f.go(i)
                }
            }
            Hit::Copy => {
                if let Some(f) = &mut g.form {
                    self.mine = f.mine.clone();
                    f.say("この機械の鍵をコピーしました", false);
                    self.send(22, 0, &[self.win, self.a[5], g4(e, 4)], &[])?
                }
            }
            Hit::No => (),
        }
        Ok(())
    }
    /// ほかのソフトが、コピーした鍵を貼ろうとしている
    fn offer(&mut self, e: &[u8]) -> std::io::Result<()> {
        let a = self.a;
        let (who, sel, ty, p) = (g4(e, 12), g4(e, 16), g4(e, 20), g4(e, 24));
        let p = if p == 0 { ty } else { p };
        let yes = if ty == a[6] {
            let l = [a[6], a[3], a[8], 31].map(u32::to_le_bytes).concat();
            self.prop(who, p, 4, 32, &l)?;
            true
        } else if [a[3], a[8], 31].contains(&ty) {
            let m = self.mine.clone();
            self.prop(who, p, ty, 8, m.as_bytes())?;
            true
        } else {
            false
        };
        let mut n = vec![31, 0, 0, 0];
        for v in [g4(e, 4), who, sel, ty, if yes { p } else { 0 }, 0, 0] {
            n.extend(v.to_le_bytes())
        }
        self.send(25, 0, &[who, 0], &n)
    }
    /// 足す画面で打ったキー
    fn typed(&mut self, g: &mut Table, h: f32, e: &[u8]) -> std::io::Result<()> {
        g.new = true;
        let (c, st) = (e[1], g2(e, 28));
        match c {
            9 => shut(g),
            36 | 104 => done(self.dir, &self.t, g, h),
            _ if st & 4 != 0 && self.keys.sym(c, 0) == 0x76 => {
                let a = self.a;
                self.send(24, 0, &[self.win, a[5], a[3], a[7], g4(e, 4)], &[])?
            }
            _ => {
                if let Some(f) = &mut g.form {
                    f.key(c, st, |c, i| self.keys.sym(c, i))
                }
            }
        }
        Ok(())
    }
    /// 一覧で打ったキー。場所の番号で見る（上・下・Enter・テンキーの Enter・空白・Esc。どの字の並びでも同じ）。true なら閉じる
    fn key(&mut self, g: &mut Table, h: f32, c: u8) -> bool {
        let n = g.rows.len();
        // Delete のほかのキーを打ったら、消すのはやめる
        if g.gone.take().is_some() {
            g.msg.clear()
        }
        match c {
            111 => g.sel = g.sel.saturating_sub(1),
            116 => g.sel = (g.sel + 1).min(n.saturating_sub(1)),
            36 | 104 | 65 if n > 0 => self.view(g, g.sel),
            9 => return true,
            _ => (),
        }
        g.new = true;
        show(g, h);
        false
    }
    /// 相手の画面を、別の窓で開く。開いているあいだに、もう一度押しても増やさない
    fn view(&mut self, g: &mut Table, i: usize) {
        let Some(r) = g.rows.get_mut(i).filter(|r| r.open == 0) else {
            return;
        };
        let n = r.name.clone();
        match Command::new(&self.me)
            .args(["--view", &n])
            .env("TSH_LIST", std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => {
                r.open = 1;
                g.msg.clear();
                g.gone = None;
                self.kids.push((n, c))
            }
            Err(e) => g.msg = format!("開けません（{e}）"),
        }
        g.new = true
    }
}
/// Delete を押した。2 回目なら、消す相手の名前を返す
fn delete(g: &mut Table) -> Option<String> {
    let n = g.rows.get(g.sel)?.name.clone();
    if g.gone.take().as_ref() == Some(&n) {
        return Some(n);
    }
    g.msg = format!("{n}\nこの一覧から消すには、もう一度 Delete を押してください");
    g.gone = Some(n);
    None
}
