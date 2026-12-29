//! 頼む側: 残る命令を見る。線が切れたら自分でつなぎ直し、続きから受け取る
use super::*;

/// つなぎ直しをあきらめるまで
const PATIENCE: Duration = Duration::from_secs(1800);
/// Ctrl＋]。端末から離れる（命令は続く）
const LEAVE: u8 = 0x1d;

/// いまの線と、まだ渡していない打った字
#[derive(Default)]
struct Line {
    out: Option<Out>,
    /// 番人までつながった（ここから先は、打った物が届く）
    ready: bool,
    early: Vec<u8>,
}
type Slot = Arc<Mutex<Line>>;
pub(crate) fn hold(dir: &Path, host: &str, name: &str, tty: bool, cmd: &str) -> Result<i32, E> {
    check(name)?;
    let (_, at, peer) = find(hosts(dir)?, host)?;
    let tty = tty || cmd.is_empty();
    let real = tty && pty::tty();
    let line = Slot::default();
    let left = Arc::new(AtomicBool::new(false));
    if real {
        eprintln!(
            "「{name}」に入ります。Ctrl＋] で離れます（動いている物は続きます。戻るには同じ命令）"
        )
    } else {
        eprintln!("「{name}」は、線が切れても続きます。続きを見る: tsh {host} --keep {name}　止める: tsh {host} --stop {name}")
    }
    let raw = if real { pty::Raw::new() } else { None };
    if real {
        typing(line.clone(), left.clone());
        resizing(line.clone(), left.clone())
    }
    let (mut place, mut sure, mut since) = (FRESH, false, None::<Instant>);
    let nl = if raw.is_some() { "\r\n" } else { "\n" };
    loop {
        // 始まったのが確かになったら、あとは続きを見るだけ
        let (c, r) = pty::window();
        let first = wire::keep(&wire::Keep {
            tty,
            cols: c,
            rows: r,
            at: place,
            name: name.into(),
            cmd: if sure { String::new() } else { cmd.into() },
        });
        let mut said = false;
        let got = dial(dir, &at, &peer).and_then(|(s, se)| {
            let r = view(s, se, &first, &line, &mut place, &mut said);
            let mut l = line.lock().unwrap();
            (l.out, l.ready) = (None, false);
            r
        });
        if left.load(SeqCst) {
            drop(raw);
            eprintln!("\n「{name}」から離れました。続いています");
            return Ok(0);
        }
        if said {
            if since.is_some() {
                since = None
            }
            sure = true;
            if place == FRESH {
                place = 0
            }
        }
        let why = match got {
            Ok(Some(c)) => return Ok(c),
            Ok(None) => "線が切れました".to_string(),
            Err(e) => e.to_string(),
        };
        if !sure {
            drop(raw);
            return Err(format!("{why}。始まったかどうか分かりません（tsh {host} --keeps で確かめられます）。相手の tsh が v0.8.0 より古いと、使えません").into());
        }
        let t = *since.get_or_insert_with(|| {
            eprint!("{nl}tsh: {why}。命令は続いています。つなぎ直しています…{nl}");
            Instant::now()
        });
        if t.elapsed() > PATIENCE {
            drop(raw);
            return Err(format!(
                "つながりません。命令は続いているはずです（続きを見る: tsh {host} --keep {name}）"
            )
            .into());
        }
        for _ in 0..if t.elapsed().as_secs() < 10 { 5 } else { 30 } {
            std::thread::sleep(Duration::from_millis(100));
            if left.load(SeqCst) {
                break;
            }
        }
    }
}
fn check(name: &str) -> Result<(), E> {
    if named(name) {
        return Ok(());
    }
    Err("呼び名に使えるのは 40 字までで、/ \\ : * ? \" < > | と、頭の「-」は使えません".into())
}
/// 1 本の線で、見られる所まで見る。終わったら番号、切れたら None
fn view(
    s: TcpStream,
    se: Session,
    first: &[u8],
    line: &Mutex<Line>,
    place: &mut u64,
    said: &mut bool,
) -> Result<Option<i32>, E> {
    let Session { tx, mut rx, .. } = se;
    let mut r = s.try_clone()?;
    r.set_read_timeout(Some(IDLE))?;
    s.set_write_timeout(Some(IDLE))?;
    let out: Out = Arc::new(Mutex::new((s, tx)));
    if !put(&out, first) {
        return Ok(None);
    }
    let end = Arc::new(AtomicBool::new(false));
    beat(&out, &end);
    line.lock().unwrap().out = Some(out.clone());
    let code = loop {
        let Some(m) = read(&mut r, &mut rx, MAX) else {
            break None;
        };
        match m[..] {
            [0x33] => {
                *said = true;
                let mut l = line.lock().unwrap();
                l.ready = true;
                let d = std::mem::take(&mut l.early);
                if !d.is_empty() {
                    put(&out, &msg(0x21, &d));
                }
            }
            [0x35, ref p @ ..] if p.len() >= 9 => {
                *place = u64::from_le_bytes(p[..8].try_into()?);
                if p[8] == 0x31 {
                    std::io::stderr().write_all(&p[9..])?
                } else {
                    let mut o = std::io::stdout();
                    o.write_all(&p[9..])?;
                    o.flush()?
                }
            }
            [0x31, ref d @ ..] => std::io::stderr().write_all(d)?,
            [0x32, ref c @ ..] if c.len() == 4 => {
                break Some(i32::from_le_bytes(c.try_into()?));
            }
            _ => (),
        }
    };
    end.store(true, SeqCst);
    Ok(code)
}
fn typing(line: Slot, left: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let (mut i, mut b) = (std::io::stdin(), vec![0; 4096]);
        while let Ok(n @ 1..) = i.read(&mut b) {
            let d = &b[..n];
            let mut l = line.lock().unwrap();
            // 線が無い間は、Ctrl＋C でもやめられる
            if d.contains(&LEAVE) || !l.ready && d.contains(&3) {
                left.store(true, SeqCst);
                if let Some(o) = &l.out {
                    knife(o)()
                }
                return;
            }
            if !l.ready {
                if l.early.len() + n <= 4096 {
                    l.early.extend_from_slice(d)
                }
                continue;
            }
            let o = l.out.clone();
            drop(l);
            if let Some(o) = o {
                put(&o, &msg(0x21, d));
            }
        }
    });
}
fn resizing(line: Slot, left: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut was = pty::window();
        while !left.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(250));
            let n = pty::window();
            if n != was {
                was = n;
                let o = line.lock().unwrap().out.clone();
                if let Some(o) = o {
                    put(&o, &wire::size(n.0, n.1));
                }
            }
        }
    });
}
/// 残る命令の一覧
pub(crate) fn table(dir: &Path, host: &str) -> Result<i32, E> {
    ask(dir, host, &[0x2a])
}
pub(crate) fn stop(dir: &Path, host: &str, name: &str) -> Result<i32, E> {
    check(name)?;
    ask(dir, host, &msg(0x2b, name.as_bytes()))
}
fn ask(dir: &Path, host: &str, m: &[u8]) -> Result<i32, E> {
    call(dir, host, m, false, None, &mut std::io::stdout())
        .map_err(|e| format!("{e}（相手の tsh が v0.8.0 より古いと、使えません）").into())
}
