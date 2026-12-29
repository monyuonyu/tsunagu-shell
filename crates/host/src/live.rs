//! 1 本の線の始まりから終わりまで（登録の確認・名簿・切る）
use super::*;

/// つながっている線の名簿。外れるときに自分を消す
pub(crate) struct Line {
    list: &'static Mutex<Vec<(u64, [u8; 32], TcpStream)>>,
    id: u64,
}
impl Drop for Line {
    fn drop(&mut self) {
        self.list.lock().unwrap().retain(|x| x.0 != self.id)
    }
}
pub(crate) static WAIT: Mutex<Vec<(u64, [u8; 32], TcpStream)>> = Mutex::new(Vec::new());
pub(crate) static LIVE: Mutex<Vec<(u64, [u8; 32], TcpStream)>> = Mutex::new(Vec::new());
pub(crate) fn line(
    list: &'static Mutex<Vec<(u64, [u8; 32], TcpStream)>>,
    fp: [u8; 32],
    s: &TcpStream,
) -> Option<Line> {
    static N: AtomicU64 = AtomicU64::new(0);
    let id = N.fetch_add(1, SeqCst);
    list.lock().ok()?.push((id, fp, s.try_clone().ok()?));
    Some(Line { list, id })
}
pub(crate) fn cut(l: &(u64, [u8; 32], TcpStream)) {
    let _ = l.2.shutdown(Shutdown::Both);
}
/// 全部切り、押したままの物が離されるのを少し待つ
pub fn shut() {
    if let Ok(l) = LIVE.lock() {
        l.iter().for_each(cut)
    }
    std::thread::sleep(Duration::from_millis(400))
}

/// 相手がまだつながっているか（登録が決まるまで、相手は何も送ってこない）
pub(crate) fn there(s: &TcpStream) -> bool {
    let _ = s.set_read_timeout(Some(Duration::from_millis(1)));
    match s.peek(&mut [0]) {
        Ok(n) => n > 0,
        Err(e) => matches!(
            e.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ),
    }
}
/// 見ている人の知らせ。同じ中身なら出し直さない
pub(crate) fn tell(m: &str) {
    static WAS: Mutex<String> = Mutex::new(String::new());
    let mut w = WAS.lock().unwrap();
    if *w != m {
        *w = m.into();
        ui::status(m)
    }
}
pub(crate) fn serve(mut s: TcpStream, dir: &Path, me: &Id, seen: &Mutex<Seen>) {
    let ip = s
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    let Some(w) = line(&WAIT, [0; 32], &s) else {
        return;
    };
    {
        let mut l = WAIT.lock().unwrap();
        if l.len() > 64 {
            cut(&l.remove(0))
        }
    } // いっぱいなら、名乗らずに居座っている一番古い相手を切る
    let book = match load(dir) {
        Ok(b) => b,
        Err(e) => return log(dir, &format!("一覧を読めない {e}")),
    };
    let peers: Vec<Peer> = book.iter().map(|r| r.peer.clone()).collect();
    let Some((mut se, who, fp)) = accept(&mut s, me, &peers, seen, || drop(w)) else {
        if let Some(m) = late(seen) {
            log(dir, &format!("{m} {ip}"))
        }
        return;
    };
    let mut row = book[who].clone();
    if row.waiting() {
        static ASK: Mutex<()> = Mutex::new(());
        let Ok(_g) = ASK.try_lock() else { return };
        let n = number(&fp);
        if row.allow == format!("no:{}", hex(&fp)) {
            let _ = write(&mut s, &mut se.tx, &[4]);
            return;
        }
        if !row.allowed(&fp) {
            let t = Instant::now();
            const MAX_ASK: Duration = Duration::from_secs(175);
            log(dir, &format!("番号を確かめる {n} {ip}"));
            let yes = ui::confirm(&format!("携帯やパソコンの画面に出ている番号は\n\n　　{n}\n\nですか？\n\n「はい」を押すと、その端末からこの画面を見て操作できるようになります。\n番号が違うときは「いいえ」を押してください。"), move || t.elapsed() < MAX_ASK); // 端末の線が切れても、窓は出したまま
            let Some(yes) = yes else {
                log(dir, &format!("確かめの窓を出せない（鍵がかかっているか、知らせの係がいない）。許すなら tsh --desk --approve {}", digits(&n)));
                let _ = write(&mut s, &mut se.tx, &[&[3u8][..], format!("相手の画面に、確かめの窓を出せませんでした。画面の鍵を解いてからやり直すか、相手の機械で「tsh --desk --approve {}」と打ってください", digits(&n)).as_bytes()].concat());
                return;
            };
            if !yes && t.elapsed() >= MAX_ASK {
                log(dir, &format!("答えが無かった {n}"));
                return;
            }
            if !decide(dir, &row.peer.psk, &fp, yes) {
                if yes {
                    log(dir, &format!("時間切れ {n}"));
                    ui::notice("登録のコードが時間切れでした。コードを出し直してください")
                }
                return;
            }
            if !yes {
                log(dir, &format!("登録を断った {n}"));
                let _ = write(&mut s, &mut se.tx, &[4]);
                return;
            }
            log(dir, &format!("「はい」が押された {n}"));
            if !there(&s) {
                return;
            }
        }
        let Some(done) = enrol(dir, &row, fp, se.fresh.0) else {
            log(dir, &format!("登録できず {} {ip}", row.name));
            return ui::notice("登録できませんでした。コードを出し直してください");
        };
        row = done;
        log(dir, &format!("登録 {} {ip}", row.label()));
        ui::notice(&format!("{}を登録しました", row.label()))
    }
    {
        let mut l = LIVE.lock().unwrap();
        l.retain(|x| {
            let same = x.1 == fp;
            if same {
                cut(x)
            }
            !same
        });
        if l.len() >= 2 {
            drop(l);
            let m = "いま 2 台が見ています。同時に見られるのは 2 台までです";
            let _ = write(&mut s, &mut se.tx, &[&[3u8][..], m.as_bytes()].concat());
            return;
        }
    }
    let Some(_live) = line(&LIVE, fp, &s) else {
        return;
    };
    os::brisk(true);
    log(dir, &format!("つながった {} {ip}", row.label()));
    tell(&format!("{} が見ています", row.label()));
    let t = Instant::now();
    show(s, se, || {
        load(dir).map_or(true, |b| {
            b.iter()
                .any(|r| r.peer.fp == fp && r.peer.psk == row.peer.psk)
        })
    }); // 同じ端末は 1 本だけ。新しい方を残す
    log(
        dir,
        &format!("切れた {} {}秒", row.label(), t.elapsed().as_secs()),
    );
    os::brisk(false);
    drop(_live);
    let left = LIVE.lock().unwrap().last().map(|x| x.1);
    tell(&match left {
        None => "待っています".into(),
        Some(f) => format!(
            "{} が見ています",
            load(dir)
                .ok()
                .and_then(|b| b.iter().find(|r| r.peer.fp == f).map(|r| r.label()))
                .unwrap_or("ほかの端末".into())
        ),
    });
}
