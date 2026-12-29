//! 入れる端末の登録（待つ側）。画面と命令で 1 つの名簿（shared）と、前の形（命令だけの名簿 serve/peers.txt）の両方を扱う
use super::*;

/// この機械を見せる側の登録の道具（見出し・tsh --desk に続ける言葉）。url.txt は入れる道具（install-*.sh）が書く、携帯で開くページの場所。無ければ QR の登録は出さない。1 つ目は管理者の権限が要るか
pub(crate) fn chores() -> (bool, Vec<(&'static str, Vec<String>)>) {
    let d = shared_book();
    let url = d
        .as_ref()
        .and_then(|d| fs::read_to_string(rights(d).join("url.txt")).ok())
        .map(|u| u.trim().to_owned())
        .filter(|u| u.starts_with("https://") && !u.contains(['"', ' ']));
    let s = |v: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = v.iter().map(|x| x.to_string()).collect();
        if let (true, Some(d)) = (cfg!(windows), &d) {
            v.extend(["--data".into(), d.display().to_string()])
        }
        v
    };
    let me = host();
    let mut v = vec![];
    if let Some(u) = &url {
        v.push(("携帯などを登録（QR）", s(&["--pair", "端末", "--url", u])))
    }
    v.extend([
        ("鍵で端末を登録", s(&["--allow-ask", "--name", &me])),
        ("登録した端末を見る", s(&["--list"])),
        ("登録を全部取り消す", s(&["--renew"])),
    ]);
    (cfg!(windows) && d.is_some(), v)
}
/// 登録は、画面と 1 つ（名簿は tsunagu_host::data()、命令の許しは book.rs の rights）。前の形（命令だけの名簿 serve/peers.txt）で使ってきた機械は None で、--share するまでそのまま
pub(crate) fn shared_book() -> Option<PathBuf> {
    let d = tsunagu_host::data();
    shared(&d).then_some(d)
}
pub(crate) fn gone(n: usize) -> Result<i32, E> {
    if n == 0 {
        return Err("その名前か番号の端末は、登録されていません（tsh --list）".into());
    }
    println!("{n} 台を取り消しました");
    Ok(0)
}
/// 待つ側として名乗る鍵
pub(crate) fn mine(sd: &Path) -> std::io::Result<Id> {
    identity(shared_book().as_deref().unwrap_or(sd))
}
/// 前の形の登録が無ければ、始めから 1 つの形にする
pub(crate) fn begin(sd: &Path) -> Result<(), E> {
    let d = tsunagu_host::data();
    if shared(&d) || load(sd)?.iter().any(|r| !r.waiting()) {
        return Ok(());
    }
    fs::create_dir_all(&d)?;
    let _ = identity(&d)?;
    set_commands(&d, |_| ())?;
    Ok(())
}
/// 待つ側の名簿の置き場。1 つの形なら画面と同じ所、前の形なら sd
fn book(sd: &Path) -> PathBuf {
    shared_book().unwrap_or(sd.to_owned())
}
fn one_book() -> Result<PathBuf, E> {
    shared_book().ok_or("この機械は、登録がまだ 1 つになっていません（tsh --share）".into())
}
/// --share: 前の形の登録を、1 つの形に移す。両方に登録のある端末にだけ、命令も許す
pub(crate) fn share(sd: &Path) -> Result<i32, E> {
    let d = tsunagu_host::data();
    if shared(&d) {
        println!("登録は、もう 1 つになっています");
        return Ok(0);
    }
    fs::create_dir_all(&d)?;
    let _ = identity(&d)?;
    let (new, old) = (load(&d)?, load(sd)?);
    let mut go = vec![];
    for r in old.iter().filter(|r| !r.waiting()) {
        if new.iter().any(|x| x.peer.fp == r.peer.fp) {
            go.push(r.peer.fp)
        } else {
            println!(
                "引き継げない（画面の名簿に無い。登録し直してください）: {}",
                r.label()
            )
        }
    }
    set_commands(&d, |c| c.extend(&go))?;
    println!("登録を 1 つにしました。命令も打てる端末 {} 台", go.len());
    Ok(0)
}
/// --commands: 登録した端末に、命令も許す・画面だけにする
pub(crate) fn command_right(who: &str, on: bool) -> Result<i32, E> {
    let l = grant(&one_book()?, who, on)?;
    let done = if on {
        "許しました"
    } else {
        "許さないようにしました"
    };
    println!("{l} に、命令を{done}");
    Ok(0)
}
/// --list: 入れる端末と、行き先
pub(crate) fn show_list(dir: &Path, sd: &Path) -> Result<i32, E> {
    let one = shared_book();
    let can = one.as_deref().map(commands).transpose()?;
    for r in load(&book(sd))? {
        let what = match &can {
            _ if r.waiting() => format!("{}（登録待ち）", r.name),
            None => r.label(),
            Some(c) if c.contains(&r.peer.fp) => format!("{}\t画面・命令", r.label()),
            Some(_) => format!("{}\t画面", r.label()),
        };
        println!("入れる端末\t{what}")
    }
    for h in hosts(dir)? {
        println!("行き先\t{}\t{}", h.0, h.1)
    }
    Ok(0)
}
/// --remove
pub(crate) fn take_out(sd: &Path, who: &str) -> Result<i32, E> {
    gone(remove(&book(sd), who)?)
}
/// --serve-key: 待つ側として名乗る鍵の 1 行
pub(crate) fn serve_key(sd: &Path) -> Result<i32, E> {
    begin(sd)?;
    println!("{}", key_line(&mine(sd)?, &host()));
    Ok(0)
}
/// --allow: この鍵の相手を入れる
pub(crate) fn let_in(sd: &Path, name: &str, key: &str) -> Result<i32, E> {
    match shared_book() {
        Some(d) => {
            let p = identity(&d)?
                .with(&unline(key)?)
                .ok_or("その鍵は使えません")?;
            let r = admit(&d, name, p)?;
            println!("{} を許しました（画面・命令）", r.label())
        }
        None => println!("{} を許しました", allow(sd, name, key)?),
    }
    Ok(0)
}
/// --renew: 前の形のときだけ。1 つの形では、画面も一緒に取り消すことになるので、そちらの道具に任せる
pub(crate) fn start_over(sd: &Path) -> Result<i32, E> {
    if shared_book().is_some() {
        return Err("この機械では、登録は画面と 1 つです。tsh --desk --renew で、画面と命令の両方を取り消します".into());
    }
    renew(sd)?;
    println!("全部取り消し、鍵を作り直しました");
    Ok(0)
}
/// 登録のコード（10 分・1 台だけ）。返すのは、待っている行の合言葉
fn new_code(sd: &Path, name: &str) -> Result<[u8; 32], E> {
    let psk = pending(sd, name, "")?;
    println!("{}", b64(&[&mine(sd)?.fp()[..], &psk].concat()));
    Ok(psk)
}
/// --code: コードだけを出す（番号は、あとで --approve）
pub(crate) fn code(sd: &Path, name: &str) -> Result<i32, E> {
    new_code(sd, name).map(|_| 0)
}
/// --pair: コードを出し、相手の番号を聞いて、登録が済むまで見届ける
pub(crate) fn pair(sd: &Path, name: &str) -> Result<i32, E> {
    let psk = new_code(sd, name)?;
    eprint!("\nこのコードを、入りたい側の「tsh --add 名前 番地:番号」に貼り付けてください（10 分・1 台だけ）。\n相手に出た 6 桁の番号: ");
    let mut x = String::new();
    std::io::stdin().lock().read_line(&mut x)?;
    let n = digits(&x);
    let asked = edit(sd, |b| {
        let i = b
            .iter()
            .position(|r| r.waiting() && r.peer.psk == psk)
            .filter(|_| n.len() == 6);
        match i {
            Some(i) => b[i].allow = format!("ok:{n}"),
            None => b.retain(|r| r.peer.psk != psk),
        }
        i.is_some()
    })?;
    if !asked {
        return Err("登録をやめました".into());
    }
    for _ in 0..100 {
        if load(sd)?.iter().all(|r| r.peer.psk != psk) {
            eprintln!("登録しました");
            return Ok(0);
        }
        std::thread::sleep(Duration::from_millis(100))
    }
    edit(sd, |b| b.retain(|r| r.peer.psk != psk))?;
    Err("その番号の相手は来ていません。登録をやめました".into())
}
/// --approve: 登録待ちに、この番号の端末を許す
pub(crate) fn say_yes(sd: &Path, n: &str) -> Result<i32, E> {
    match approve(sd, n)? {
        0 => Err("登録待ちの端末がありません".into()),
        k => {
            println!("{k} 件を許しました");
            Ok(0)
        }
    }
}
