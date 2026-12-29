//! 一覧の窓。相手は 1 枚のカードで、つながるかを点の色で出す
use super::*;

#[derive(Clone)]
pub(crate) struct Row {
    name: String,
    at: String,
    on: Option<bool>,
}
pub(crate) struct Table {
    rows: Vec<Row>,
    sel: usize,
    hot: Hit,
    off: i32,
    busy: Option<String>,
    msg: String,
    bad: bool,
}
pub(crate) static TABLE: Mutex<Table> = Mutex::new(Table {
    rows: vec![],
    sel: 0,
    hot: Hit::No,
    off: 0,
    busy: None,
    msg: String::new(),
    bad: false,
});
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Hit {
    No,
    Card(usize),
    More(usize),
    Add,
    Set,
}
pub(crate) const CARD: i32 = 68;
pub(crate) const TOP: i32 = 84;
const FOOT: i32 = 76;
impl Table {
    /// 下の、カードを置かない所の高さ（知らせが出ている間は、その分も）
    fn foot(&self) -> i32 {
        dp(FOOT) + if self.msg.is_empty() { 0 } else { dp(40) }
    }
}
pub(crate) fn fill() {
    let v = crate::cards(dir()).unwrap_or_default();
    {
        let mut t = TABLE.lock().unwrap();
        let old = std::mem::take(&mut t.rows);
        t.rows = v
            .into_iter()
            .map(|x| Row {
                on: old
                    .iter()
                    .find(|o| o.name == x.0 && o.at == x.1)
                    .and_then(|o| o.on),
                name: x.0,
                at: x.1,
            })
            .collect();
        t.sel = t.sel.min(t.rows.len().saturating_sub(1));
    }
    probe();
    scroll(LIST.load(SeqCst), 0) // 消して短くなったときに、空きが残らないように
}
pub(crate) fn say(m: &str, bad: bool) {
    {
        let mut t = TABLE.lock().unwrap();
        t.msg = m.into();
        t.bad = bad;
    }
    redraw(LIST.load(SeqCst))
}
/// 相手が電源を入れて待っているかを、つなぐ所までだけ試す
pub(crate) fn probe() {
    let l = LIST.load(SeqCst);
    for r in TABLE.lock().unwrap().rows.clone() {
        std::thread::spawn(move || {
            use std::net::ToSocketAddrs;
            let on = r.at.to_socket_addrs().ok().is_some_and(|mut a| {
                a.any(|a| {
                    std::net::TcpStream::connect_timeout(&a, Duration::from_millis(1500)).is_ok()
                })
            });
            if let Some(x) = TABLE
                .lock()
                .unwrap()
                .rows
                .iter_mut()
                .find(|x| x.name == r.name)
            {
                x.on = Some(on)
            }
            redraw(l)
        });
    }
}
/// つながった相手。films は、この機械で開ける動画の種類（CAN_H264・CAN_HEVC）
pub(crate) struct Session1 {
    pub(crate) name: String,
    pub(crate) s: std::net::TcpStream,
    pub(crate) se: tsunagu_net::core::proto::Session,
    pub(crate) films: u8,
}
type Dialed = Result<Session1, String>;
/// 別の糸でつなぎ、つながったら LIST_DIALED で知らせる
pub(crate) fn open(n: &str) {
    let l = LIST.load(SeqCst);
    {
        let mut t = TABLE.lock().unwrap();
        if t.busy.is_some() {
            return;
        }
        t.busy = Some(n.into());
        t.msg.clear();
    }
    redraw(l);
    let n = n.to_owned();
    std::thread::spawn(move || {
        let r = (|| -> Result<_, E> {
            let (name, at, p) = crate::find(crate::views(dir())?, &n)?;
            let (s, se) = crate::dial(dir(), &at, &p)?;
            // 動画の部品を調べるのも、ここで（窓の糸でやると、COM の決まりがファイルを選ぶ窓と合わなくなる。待たせもする）
            Ok(Session1 {
                name,
                s,
                se,
                films: unfilm::kinds(),
            })
        })();
        let r: Dialed = r.map_err(|e| e.to_string());
        post_box(l, LIST_DIALED, r)
    });
}
pub(crate) fn card(i: usize, off: i32, r: Rc) -> Rc {
    let y = dp(TOP) + i as i32 * dp(CARD + 10) - off;
    Rc {
        l: dp(20),
        t: y,
        r: r.r - dp(20),
        b: y + dp(CARD),
    }
}
pub(crate) fn more(c: Rc) -> Rc {
    Rc {
        l: c.r - dp(46),
        t: c.t + dp(16),
        r: c.r - dp(10),
        b: c.b - dp(16),
    }
}
pub(crate) fn plus(r: Rc) -> Rc {
    Rc {
        l: dp(20),
        t: r.b - dp(60),
        r: r.r - dp(20),
        b: r.b - dp(18),
    }
}
pub(crate) fn gear(r: Rc) -> Rc {
    Rc {
        l: r.r - dp(60),
        t: dp(20),
        r: r.r - dp(20),
        b: dp(60),
    }
}
/// この機械の登録の道具を、メニューで選ぶ。名簿は管理者しか読めないので、Windows の確認が出る
pub(crate) fn settings(h: H) {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            h: H,
            v: *const u16,
            f: *const u16,
            a: *const u16,
            d: *const u16,
            s: i32,
        ) -> H;
    }
    let (admin, v) = crate::chores();
    unsafe {
        let mut r = Rc::default();
        GetClientRect(h, &mut r);
        let g = gear(r);
        let mut p = [g.l, g.b];
        ClientToScreen(h, &mut p);
        let u = CreatePopupMenu();
        AppendMenuW(u, 2, 0, w("この機械の画面を見せる相手").as_ptr());
        AppendMenuW(u, 0x800, 0, null_mut());
        for (i, x) in v.iter().enumerate() {
            AppendMenuW(u, 0, i + 1, w(x.0).as_ptr());
        }
        let k = TrackPopupMenu(u, 0x100, p[0], p[1], 0, h, null_mut()) as usize;
        DestroyMenu(u);
        let Some(x) = k.checked_sub(1).and_then(|i| v.get(i)) else {
            return;
        };
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let a = format!(
            "--desk {}",
            x.1.iter()
                .map(|a| format!("\"{a}\""))
                .collect::<Vec<_>>()
                .join(" ")
        );
        if ShellExecuteW(
            h,
            w(if admin { "runas" } else { "open" }).as_ptr(),
            w(&exe.display().to_string()).as_ptr(),
            w(&a).as_ptr(),
            null_mut(),
            1,
        ) <= 32
        {
            say(
                "開けませんでした（Windows の確認で「いいえ」を押したときも、こう出ます）",
                true,
            )
        }
    }
}
pub(crate) fn hit(h: H, p: (i32, i32)) -> Hit {
    let mut r = Rc::default();
    unsafe {
        GetClientRect(h, &mut r);
    }
    if inside(gear(r), p) {
        return Hit::Set;
    }
    if inside(plus(r), p) {
        return Hit::Add;
    }
    let t = TABLE.lock().unwrap();
    if p.1 < dp(TOP) - dp(6) || p.1 > r.b - t.foot() {
        return Hit::No;
    }
    for i in 0..t.rows.len() {
        let c = card(i, t.off, r);
        if inside(more(c), p) {
            return Hit::More(i);
        }
        if inside(c, p) {
            return Hit::Card(i);
        }
    }
    Hit::No
}
pub(crate) fn draw_list(a: &Art, r: Rc) {
    let l = look();
    let t = TABLE.lock().unwrap();
    if t.rows.is_empty() {
        nobody(a, &l, r)
    }
    for i in 0..t.rows.len() {
        let c = card(i, t.off, r);
        if c.b < dp(TOP) - dp(80) || c.t > r.b {
            continue;
        }
        row(a, &l, &t, i, c)
    }
    let back = |q: Rc| unsafe {
        let k = CreateSolidBrush(bgr(l.bg));
        FillRect(a.d, &q, k);
        DeleteObject(k);
    };
    back(Rc {
        b: dp(TOP) - dp(8),
        ..r
    });
    back(Rc {
        t: r.b - t.foot(),
        ..r
    });
    a.say(
        Rc {
            l: dp(22),
            t: dp(14),
            r: r.r,
            b: dp(46),
        },
        "画面を開く",
        22,
        700,
        l.ink,
        0x24,
    );
    a.say(
        Rc {
            l: dp(22),
            t: dp(46),
            r: r.r - dp(20),
            b: dp(70),
        },
        "押すと、その機械の画面を開きます",
        13,
        400,
        l.soft,
        0x24,
    );
    if t.hot == Hit::Set {
        a.slab(gear(r), dp(8), l.line, 255, None)
    }
    a.say(gear(r), "\u{e713}", 18, 0, l.soft, 0x25);
    if !t.msg.is_empty() {
        a.say(
            Rc {
                l: dp(22),
                t: r.b - dp(FOOT) - dp(36),
                r: r.r - dp(20),
                b: r.b - dp(FOOT) + dp(8),
            },
            &t.msg,
            13,
            400,
            if t.bad {
                if l.dark {
                    0xffa59a
                } else {
                    0xb3261e
                }
            } else {
                l.soft
            },
            0,
        )
    }
    button(
        a,
        plus(r),
        "\u{e710}",
        "相手を追加",
        t.rows.is_empty(),
        t.hot == Hit::Add,
    )
}
/// 相手がいないときの案内
fn nobody(a: &Art, l: &Look, r: Rc) {
    let m = Rc {
        l: dp(36),
        t: dp(150),
        r: r.r - dp(36),
        b: dp(214),
    };
    let x = r.r / 2;
    a.slab(
        Rc {
            l: x - dp(32),
            t: m.t,
            r: x + dp(32),
            b: m.b,
        },
        dp(18),
        l.tint,
        255,
        None,
    );
    a.say(
        Rc {
            l: x - dp(32),
            r: x + dp(32),
            ..m
        },
        "\u{e7f4}",
        28,
        0,
        l.key,
        0x25,
    );
    a.say(
        Rc {
            t: m.b + dp(18),
            b: m.b + dp(46),
            ..m
        },
        "まだ相手がいません",
        17,
        600,
        l.ink,
        0x25,
    );
    a.say(
        Rc {
            t: m.b + dp(50),
            b: m.b + dp(110),
            ..m
        },
        "見たい機械の鍵を交換すると、ここに並びます。",
        14,
        400,
        l.soft,
        1,
    )
}
/// 相手 1 人分（c は、その場所）
fn row(a: &Art, l: &Look, t: &Table, i: usize, c: Rc) {
    let x = &t.rows[i];
    let hot = matches!(t.hot, Hit::Card(k) | Hit::More(k) if k == i);
    let busy = t.busy.as_deref() == Some(&x.name[..]);
    a.slab(
        c,
        dp(12),
        if hot || busy { l.hot } else { l.card },
        255,
        Some(if i == t.sel { l.key } else { l.line }),
    );
    let k = Rc {
        l: c.l + dp(14),
        t: c.t + dp(14),
        r: c.l + dp(54),
        b: c.t + dp(54),
    };
    a.slab(k, dp(10), l.tint, 255, None);
    a.say(k, "\u{e7f4}", 19, 0, l.key, 0x25);
    a.say(
        Rc {
            l: k.r + dp(14),
            t: c.t + dp(11),
            r: c.r - dp(52),
            b: c.t + dp(36),
        },
        &x.name,
        16,
        600,
        l.ink,
        0x24,
    );
    let (dot, w) = match (busy, x.on) {
        (true, _) => (l.key, "つないでいます…"),
        (_, Some(true)) => (0x2e9e5b, "つながります"),
        (_, Some(false)) => (0x9aa1a9, "いまは届きません"),
        _ => (0xc4c9ce, "確かめています"),
    };
    let y = c.t + dp(47);
    a.slab(
        Rc {
            l: k.r + dp(15),
            t: y - dp(4),
            r: k.r + dp(24),
            b: y + dp(5),
        },
        dp(5),
        dot,
        255,
        None,
    );
    a.say(
        Rc {
            l: k.r + dp(30),
            t: c.t + dp(36),
            r: c.r - dp(52),
            b: c.t + dp(58),
        },
        &format!("{w}　{}", x.at),
        13,
        400,
        l.soft,
        0x24,
    );
    let m = more(c);
    if t.hot == Hit::More(i) {
        a.slab(m, dp(8), l.line, 255, None)
    }
    a.say(m, "\u{e712}", 15, 0, l.soft, 0x25)
}
pub(crate) fn scroll(h: H, n: i32) {
    let mut r = Rc::default();
    unsafe {
        GetClientRect(h, &mut r);
    }
    let mut t = TABLE.lock().unwrap();
    let max = (t.rows.len() as i32 * dp(CARD + 10) - (r.b - dp(TOP) - t.foot())).max(0);
    t.off = (t.off + n).clamp(0, max);
    drop(t);
    redraw(h)
}
/// 選んでいるカードが見える所まで送る
fn reveal(h: H) {
    let mut r = Rc::default();
    unsafe { GetClientRect(h, &mut r) };
    let (c, foot) = {
        let t = TABLE.lock().unwrap();
        (card(t.sel, t.off, r), t.foot())
    };
    let (up, down) = (c.t - dp(TOP), c.b + dp(10) - (r.b - foot));
    scroll(h, if up < 0 { up } else { down.max(0) })
}
pub(crate) fn drop_row(h: H, i: usize) {
    let Some(n) = TABLE.lock().unwrap().rows.get(i).map(|x| x.name.clone()) else {
        return;
    };
    if unsafe {
        MessageBoxW(h, w(&format!("「{n}」をこの一覧から消しますか？\n\n相手の機械の登録は残ります。相手側でも取り消してください。")).as_ptr(), w("tsh").as_ptr(), 0x124)
    } == 6
    {
        let _ = crate::forget(dir(), &n);
        say("", false);
        fill()
    }
}
fn name_of(i: usize) -> Option<String> {
    TABLE.lock().unwrap().rows.get(i).map(|x| x.name.clone())
}
fn open_row(i: usize) {
    if let Some(n) = name_of(i) {
        open(&n)
    }
}
fn on_click(h: H, p: (i32, i32)) {
    match hit(h, p) {
        Hit::Card(i) => {
            TABLE.lock().unwrap().sel = i;
            open_row(i)
        }
        Hit::More(i) => {
            TABLE.lock().unwrap().sel = i;
            redraw(h);
            card_menu(h, i)
        }
        Hit::Set => settings(h),
        Hit::Add => add_open(h),
        Hit::No => (),
    }
}
fn card_menu(h: H, i: usize) {
    let k = unsafe {
        let mut r = Rc::default();
        GetClientRect(h, &mut r);
        let off = TABLE.lock().unwrap().off;
        let c = more(card(i, off, r));
        let mut p = [c.l, c.b];
        ClientToScreen(h, &mut p);
        let u = CreatePopupMenu();
        AppendMenuW(u, 0, 1, w("開く").as_ptr());
        AppendMenuW(u, 0, 2, w("一覧から消す").as_ptr());
        let k = TrackPopupMenu(u, 0x100, p[0], p[1], 0, h, null_mut());
        DestroyMenu(u);
        k
    };
    match k {
        1 => open_row(i),
        2 => drop_row(h, i),
        _ => (),
    }
}
fn on_key(h: H, k: usize) {
    let (n, s) = {
        let t = TABLE.lock().unwrap();
        (t.rows.len(), t.sel)
    };
    match k {
        38 | 40 => {
            let s = if k == 38 {
                s.saturating_sub(1)
            } else {
                (s + 1).min(n.saturating_sub(1))
            };
            TABLE.lock().unwrap().sel = s;
            reveal(h)
        }
        13 | 32 if n == 0 => add_open(h),
        13 | 32 => open_row(s),
        46 => drop_row(h, s),
        78 | 45 => add_open(h),
        _ => (),
    }
    redraw(h)
}
fn dialed(h: H, r: Dialed) {
    TABLE.lock().unwrap().busy = None;
    let shown = r.and_then(|d| show(d).ok_or("始められませんでした".into()));
    say(shown.as_ref().err().map_or("", |e| e), shown.is_err());
    unsafe { ShowWindow(h, if shown.is_ok() { 0 } else { 5 }) };
}
pub(crate) unsafe extern "system" fn list(h: H, m: u32, a: usize, l: isize) -> isize {
    scale(h);
    match m {
        0x2e0 => {
            moved(h, l);
            0
        }
        0x0f => {
            paint(h, draw_list);
            0
        }
        0x14 => 1,
        5 => {
            scroll(h, 0);
            0
        }
        0x24 => {
            let p = l as *mut [i32; 10];
            (*p)[6] = dp(360);
            (*p)[7] = dp(400);
            0
        }
        0x20a => {
            scroll(h, -((a >> 16) as i16 as i32) * dp(CARD) / 120);
            0
        }
        0x113 => {
            #[link(name = "user32")]
            extern "system" {
                fn IsWindowVisible(h: H) -> i32;
            }
            if IsWindowVisible(h) != 0 {
                probe()
            }
            0
        }
        0x200 => {
            let n = hit(h, at(l));
            let was = std::mem::replace(&mut TABLE.lock().unwrap().hot, n);
            if n != was {
                redraw(h)
            }
            leave(h);
            if n != Hit::No {
                SetCursor(LoadCursorW(0, 32649));
            }
            0
        }
        0x2a3 => {
            TABLE.lock().unwrap().hot = Hit::No;
            redraw(h);
            0
        }
        0x20 if l & 0xffff == 1 && TABLE.lock().unwrap().hot != Hit::No => 1,
        0x202 => {
            on_click(h, at(l));
            0
        }
        0x100 => {
            on_key(h, a);
            0
        }
        0x111 => {
            match a & 0xffff {
                2 => {
                    let s = TABLE.lock().unwrap().sel;
                    open_row(s)
                }
                3 => add_open(h),
                _ => (),
            }
            0
        }
        TEST_ROWS => TABLE.lock().unwrap().rows.len() as isize,
        LIST_DIALED => {
            dialed(h, take_box(l));
            0
        }
        LIST_BACK => {
            let s = take_box::<String>(l);
            say(&s, true);
            ShowWindow(h, 5);
            SetForegroundWindow(h);
            probe();
            0
        }
        0x10 => {
            DestroyWindow(h);
            0
        }
        2 => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, m, a, l),
    }
}
