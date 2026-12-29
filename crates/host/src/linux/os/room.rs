//! 線 1 つの係。GNOME との会話と文字入力を持ち、操作とクリップボードの頼みを順に片づける
use super::*;

/// 線の係への頼み
pub(crate) enum Do {
    Point(u16, u16),
    Nudge(i16, i16),
    Button(u8, bool),
    Wheel(i16, i16),
    Key(u16, bool),
    Text(String),
    Put(Clip, Sender<bool>),
    /// 真なら、これから変わるのを 2 秒まで待つ
    Take(bool, Sender<Got>),
}
pub(crate) static IN: Mutex<Vec<(u64, Sender<Do>)>> = Mutex::new(Vec::new());
/// どの線の係でもよい頼み（クリップボードは、どの係から見ても同じ物）
pub(crate) fn say(d: Do) {
    say_to(0, d)
}
/// 番号の係への頼み。もう無ければ捨てる（係が終わると、押したままの物は GNOME が離す）。0 なら最後の係
pub(crate) fn say_to(id: u64, d: Do) {
    if let Ok(l) = IN.lock() {
        let t = if id == 0 {
            l.last()
        } else {
            l.iter().find(|x| x.0 == id)
        };
        if let Some((_, t)) = t {
            let _ = t.send(d);
        }
    }
}
/// 画面の一覧・いま見せている番号・つなぎ方が変わったので始め直すか
#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) now: u8,
    pub(crate) panes: Vec<Pane>,
    pub(crate) names: Vec<String>,
    pub(crate) redo: bool,
    /// いまの係が調べた物か（始め直している間は、前の係の物を見せておく）
    pub(crate) fresh: bool,
    /// クリップボードに入れたファイル。係が替わると GNOME は忘れるので、次の係が入れ直す
    pub(crate) files: Option<Clip>,
}
pub(crate) type List = Arc<Mutex<Shown>>;
/// 見せられないわけ。見ている人に、分かる言葉で出す
pub(crate) type Why = Arc<Mutex<String>>;
pub(crate) fn because(w: &Why, e: &std::io::Error, at: &str) {
    let t = e.to_string();
    let gnome = t.contains("org.gnome.Mutter")
        || t.contains("ServiceUnknown")
        || t.contains("NameHasNoOwner");
    let m = if t.contains("inhibit") {
        String::new()
    } else if gnome {
        format!(
            "この機械の画面は、GNOME の Wayland ではないので見せられません（いまの机: {}）",
            std::env::var("XDG_CURRENT_DESKTOP").unwrap_or("分かりません".into())
        )
    } else {
        format!("{at}（{t}）")
    };
    let mut g = w.lock().unwrap();
    if *g != m {
        if !m.is_empty() {
            eprintln!("画面を見せられない: {m}")
        }
        *g = m
    }
}
/// 線 1 つの係: GNOME との会話と文字入力を持ち、頼まれた順に片づける。GNOME に会話を閉じられたら（鍵がかかったなど）dead を立てて終わる
pub(crate) fn hand(
    rx: Receiver<Do>,
    node: Sender<u32>,
    dead: Arc<AtomicBool>,
    why: Why,
    pick: String,
    list: List,
) {
    let _end = End(dead.clone());
    let go = || -> std::io::Result<()> {
        let mut r = Room::on(&pick)?;
        let files = {
            let mut l = list.lock().unwrap();
            (l.now, l.panes, l.names) = (r.now, r.panes.clone(), r.names.clone());
            l.fresh = true;
            l.files.clone()
        };
        if let Some(c) = files {
            r.put(&c);
        }
        r.nudge(1, 0);
        r.nudge(-1, 0); /* マウスのつながっていない机では、始めの 1 回が「マウスが来た」に使われて、押しても届かない */
        let mut told = false;
        let mut ime: Option<Ime> = None;
        let mut used = Instant::now();
        let mut typed = false; // 名乗ると、途中で止められたときに本人の入力の設定が空になる。文字を入れるときだけ名乗り、使わなくなったら離れる
        let (mut key, mut wrote) = (Instant::now(), Instant::now() - Duration::from_secs(1));
        let mut seen = 0;
        let mut wait: Option<(Instant, Sender<Got>)> = None;
        loop {
            r.pump(Duration::from_millis(1))?;
            if let Some(i) = &mut ime {
                if i.pump(Duration::from_millis(1)).is_err() {
                    ime = None
                }
            }
            if ime.is_some() && used.elapsed() > Duration::from_secs(10) {
                ime = None
            }
            if r.shut {
                return Ok(());
            }
            if r.changed() {
                list.lock().unwrap().redo = true;
                return Ok(());
            }
            if !r.owns() {
                list.lock().unwrap().files = None // ほかの物がコピーされた
            }
            if let (false, Some(n)) = (told, r.node) {
                told = true;
                let _ = node.send(n);
            }
            if let Some((t, s)) = wait.take() {
                if r.turn != seen {
                    r.take_to(move |c| {
                        let _ = s.send(got(c));
                    })
                } else if t.elapsed() > Duration::from_secs(2) {
                    let _ = s.send(Got::Same);
                } else {
                    wait = Some((t, s))
                }
            }
            let mut next = match rx.recv_timeout(Duration::from_millis(4)) {
                Ok(d) => Some(d),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => return Ok(()),
            };
            while let Some(d) = next.take() {
                let gap = |t: Instant, ms: u64| {
                    if let Some(w) = Duration::from_millis(ms).checked_sub(t.elapsed()) {
                        std::thread::sleep(w)
                    }
                };
                match d {
                    // 文字は相手のソフトに届くまで少しかかる。キーと文字が追い越し合わないように間をとる
                    Do::Point(x, y) => r.point(x, y),
                    Do::Nudge(x, y) => r.nudge(x, y),
                    Do::Wheel(x, y) => r.wheel(x, y),
                    Do::Button(b, d) => {
                        gap(wrote, 100);
                        r.button(b, d);
                        key = Instant::now();
                        typed = true
                    }
                    Do::Key(k, d) => {
                        gap(wrote, 100);
                        r.key(k, d);
                        key = Instant::now();
                        typed = true
                    }
                    Do::Text(mut t) => {
                        while let Ok(d) = rx.try_recv() {
                            if let Do::Text(u) = d {
                                t += &u
                            } else {
                                next = Some(d);
                                break;
                            }
                        }
                        if ime.is_none() {
                            ime = Ime::new()
                                .map_err(|e| eprintln!("文字は 1 字ずつ送る: {e}"))
                                .ok()
                        }
                        used = Instant::now();
                        if std::mem::take(&mut typed) {
                            r.sync()?;
                            key = Instant::now()
                        }
                        let e = key + Duration::from_millis(80);
                        while Instant::now() < e {
                            if let Some(i) = &mut ime {
                                let _ = i.pump(Duration::from_millis(5));
                            } else {
                                gap(key, 80)
                            }
                        }
                        if !ime.as_mut().is_some_and(|i| i.put(&t).unwrap_or(false)) {
                            r.spell(&t)
                        }
                        wrote = Instant::now()
                    }
                    Do::Put(c, s) => {
                        let ok = r.put(&c);
                        list.lock().unwrap().files =
                            (ok && matches!(c, Clip::Files(_))).then_some(c);
                        let _ = s.send(ok);
                    }
                    Do::Take(true, s) => {
                        for _ in 0..12 {
                            r.pump(Duration::from_millis(if r.turn == 0 { 25 } else { 1 }))?;
                            if r.turn > 0 {
                                break;
                            }
                        }
                        seen = r.turn;
                        wait = Some((Instant::now(), s))
                    } // 頼みは、相手の Ctrl＋C より先に来る。いまある物は前のコピーなので、必ず次に変わるのを待つ
                    Do::Take(false, s) => r.take_to(move |c| {
                        let _ = s.send(got(c));
                    }),
                }
                if next.is_none() {
                    next = rx.try_recv().ok()
                }
            }
        }
    };
    if let Err(e) = go() {
        because(&why, &e, "画面の係と話せません")
    }
}
