//! 一覧の窓の絵と、押せる物の置き場
use super::*;

pub(super) type Box4 = [f32; 4];
pub(super) fn job(w: f32, i: usize) -> Box4 {
    [20.0, 90.0 + i as f32 * 54.0, w - 40.0, 44.0]
}
pub(super) fn gear(w: f32) -> Box4 {
    [w - 82.0, 20.0, 62.0, 32.0]
}
/// 足す画面の置き場: 自分の鍵・コピー・名前・番地・相手の鍵・戻る・登録する
pub(super) fn spots(w: f32, h: f32) -> [Box4; 7] {
    [
        [20.0, 90.0, w - 130.0, 36.0],
        [w - 102.0, 90.0, 82.0, 36.0],
        [20.0, 194.0, 150.0, 38.0],
        [180.0, 194.0, w - 200.0, 38.0],
        [20.0, 280.0, w - 40.0, 38.0],
        [20.0, h - 56.0, 100.0, 40.0],
        [130.0, h - 56.0, w - 150.0, 40.0],
    ]
}
pub(super) fn inside(b: Box4, x: f32, y: f32) -> bool {
    x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]
}
pub(super) const TOP: f32 = 84.0;
pub(super) const CARD: f32 = 68.0;
pub(super) const GAP: f32 = 10.0;
pub(super) fn foot(t: &Table) -> f32 {
    if t.msg.is_empty() {
        72.0
    } else {
        116.0
    }
}
const INK: u32 = 0x1c2024;
const SOFT: u32 = 0x636b74;
const KEY: u32 = 0x1f5fbf;
pub(super) const BG: u32 = 0xf5f6f8;
/// 絵を描く道具。長さは、拡大する前の点で渡す
struct Pen<'a> {
    o: Board,
    k: f32,
    /// 窓の大きさ
    ww: f32,
    hh: f32,
    f: &'a Face,
    /// 太い字
    b: &'a Face,
}
impl Pen<'_> {
    fn slab(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32) {
        let k = self.k;
        self.o
            .fill(&Shape::round(x * k, y * k, w * k, h * k, r * k), c)
    }
    /// 字の並び。w に入らない分は省く
    fn say(&mut self, bold: bool, x: f32, y: f32, n: f32, w: f32, t: &str, c: u32) {
        let (f, k) = (if bold { self.b } else { self.f }, self.k);
        let t = f.fit(t, n, w);
        f.say(&mut self.o, (x * k).round(), (y * k).round(), n * k, &t, c)
    }
    /// 窓の真ん中に
    fn mid(&mut self, bold: bool, y: f32, n: f32, t: &str, c: u32) {
        let f = if bold { self.b } else { self.f };
        let x = (self.ww - f.width(t, n)).max(16.0) / 2.0;
        self.say(bold, x, y, n, self.ww - 16.0, t, c)
    }
    /// 画面の印
    fn screen(&mut self, x: f32, y: f32, z: f32) {
        self.slab(x, y, z, z * 0.68, z * 0.1, KEY);
        let (a, b) = (x + z * 0.09, y + z * 0.09);
        self.slab(a, b, z * 0.82, z * 0.5, z * 0.03, 0xe6effb);
        self.slab(x + z * 0.42, y + z * 0.68, z * 0.16, z * 0.14, 0.0, KEY);
        self.slab(x + z * 0.25, y + z * 0.8, z * 0.5, z * 0.09, z * 0.04, KEY)
    }
    fn button(&mut self, [x, y, w, h]: Box4, m: &str, main: bool, hot: bool) {
        if !main {
            self.slab(x, y, w, h, 8.0, 0xd5d9de)
        }
        let e = if main { 0.0 } else { 1.0 };
        let c = match (main, hot) {
            (true, true) => 0x2a6fd4,
            (true, _) => KEY,
            (_, true) => 0xf0f5fd,
            _ => 0xffffff,
        };
        self.slab(x + e, y + e, w - e * 2.0, h - e * 2.0, 8.0 - e, c);
        let at = x + (w - self.b.width(m, 15.0)) / 2.0;
        let c = if main { 0xffffff } else { INK };
        self.say(true, at, y + h / 2.0 + 5.5, 15.0, w, m, c)
    }
}
pub(super) fn draw(t: &Table, (w, h): (usize, usize), k: f32, f: &Face, b: &Face) -> Board {
    let mut p = Pen {
        o: Board::new(w, h, BG),
        k,
        ww: w as f32 / k,
        hh: h as f32 / k,
        f,
        b,
    };
    match (&t.set, &t.form) {
        (Some(v), _) => chores(&mut p, t, v),
        (_, Some(m)) => adding(&mut p, t, m),
        _ => list(&mut p, t),
    }
    p.o
}
/// 設定
fn chores(p: &mut Pen, t: &Table, v: &[&str]) {
    let (ww, hh) = (p.ww, p.hh);
    p.say(true, 22.0, 39.0, 22.0, ww - 44.0, "設定", INK);
    p.say(
        false,
        22.0,
        63.0,
        13.0,
        ww - 44.0,
        "この機械の画面を見せる相手の登録",
        SOFT,
    );
    for (i, m) in v.iter().enumerate() {
        p.button(job(ww, i), m, false, t.hot == Hit::Job(i))
    }
    p.button(spots(ww, hh)[5], "戻る", false, t.hot == Hit::Back);
}
/// 相手を足す画面
fn adding(p: &mut Pen, t: &Table, m: &Form) {
    let (ww, hh) = (p.ww, p.hh);
    let s = spots(ww, hh);
    p.say(true, 22.0, 39.0, 22.0, ww - 44.0, "相手を追加", INK);
    for (y, a, c) in [
        (80.0, "1　この機械の鍵を、相手に渡す", ""),
        (
            184.0,
            "2　相手の名前と番地",
            "日本語の名前は、貼り付けてください",
        ),
        (270.0, "3　相手の鍵を貼り付ける", ""),
    ] {
        p.say(true, 22.0, y, 15.0, ww - 44.0, a, INK);
        let x = 32.0 + p.b.width(a, 15.0);
        p.say(false, x, y, 12.0, ww - x - 20.0, c, SOFT)
    }
    p.slab(s[0][0], s[0][1], s[0][2], s[0][3], 8.0, 0xe6effb);
    p.say(false, 30.0, 113.0, 13.0, s[0][2] - 20.0, &m.mine, INK);
    p.button(s[1], "コピー", false, t.hot == Hit::Copy);
    p.say(
        false,
        22.0,
        144.0,
        12.0,
        ww - 44.0,
        "見たい機械の「つなぐ」の設定で「鍵で端末を登録」に貼ります",
        SOFT,
    );
    p.say(
        false,
        22.0,
        336.0,
        12.0,
        ww - 44.0,
        "相手の機械に出た、tsh1 で始まる 1 行です",
        SOFT,
    );
    for i in 0..3 {
        let [x, y, w, h] = s[i + 2];
        let on = i == m.at;
        p.slab(x, y, w, h, 8.0, if on { KEY } else { 0xd5d9de });
        let e = if on { 1.5 } else { 1.0 };
        p.slab(x + e, y + e, w - e * 2.0, h - e * 2.0, 8.0 - e, 0xffffff);
        let v: Vec<char> = m.v[i].chars().collect();
        if v.is_empty() {
            p.say(
                false,
                x + 10.0,
                y + 24.0,
                14.0,
                w - 20.0,
                ["名前", "192.168.1.10:7411", "tsh1 …"][i],
                0xa3a9b0,
            )
        }
        // 長いときは、打つ所が見えるように、頭を隠す
        let q = if on { m.pos.min(v.len()) } else { 0 };
        let part = |a: usize, b: usize| v[a..b].iter().collect::<String>();
        let mut a = 0;
        while a < q && p.f.width(&part(a, q), 14.0) > w - 24.0 {
            a += 1
        }
        p.say(
            false,
            x + 10.0,
            y + 24.0,
            14.0,
            w - 20.0,
            &part(a, v.len()),
            INK,
        );
        if on {
            p.slab(
                x + 10.0 + p.f.width(&part(a, q), 14.0),
                y + 9.0,
                1.4,
                h - 18.0,
                0.0,
                KEY,
            )
        }
    }
    p.say(
        false,
        22.0,
        376.0,
        13.0,
        ww - 44.0,
        &m.said,
        if m.bad { 0xb3261e } else { 0x1b7a43 },
    );
    p.button(s[5], "戻る", false, t.hot == Hit::Back);
    p.button(s[6], "登録する", true, t.hot == Hit::Done);
}
/// 相手の一覧
fn list(p: &mut Pen, t: &Table) {
    let (ww, hh) = (p.ww, p.hh);
    if t.rows.is_empty() {
        p.slab(ww / 2.0 - 32.0, 140.0, 64.0, 64.0, 18.0, 0xe6effb);
        p.screen(ww / 2.0 - 17.0, 157.0, 34.0);
        p.mid(true, 240.0, 17.0, "まだ相手がいません", INK);
        p.mid(false, 268.0, 13.5, "相手を足すと、ここに並びます", SOFT)
    }
    for (i, r) in t.rows.iter().enumerate() {
        let y = TOP + i as f32 * (CARD + GAP) - t.off;
        if y + CARD < TOP - 80.0 || y > hh {
            continue;
        }
        let edge = if i == t.sel { KEY } else { 0xe2e5e9 };
        let e = if i == t.sel { 1.5 } else { 1.0 };
        p.slab(20.0, y, ww - 40.0, CARD, 12.0, edge);
        p.slab(
            20.0 + e,
            y + e,
            ww - 40.0 - e * 2.0,
            CARD - e * 2.0,
            12.0 - e,
            if t.hot == Hit::Card(i) {
                0xf0f5fd
            } else {
                0xffffff
            },
        );
        p.slab(34.0, y + 14.0, 40.0, 40.0, 10.0, 0xe6effb);
        p.screen(43.0, y + 24.5, 22.0);
        p.say(true, 88.0, y + 30.0, 16.0, ww - 124.0, &r.name, INK);
        let (dot, m) = match r.on {
            _ if r.open > 0 => (KEY, "開いています"),
            Some(true) => (0x2e9e5b, "つながります"),
            Some(false) => (0x9aa1a9, "いまは届きません"),
            None => (0xc4c9ce, "確かめています"),
        };
        p.slab(89.0, y + 43.0, 9.0, 9.0, 4.5, dot);
        p.say(
            false,
            104.0,
            y + 52.0,
            13.0,
            ww - 140.0,
            &format!("{m}　{}", r.at),
            SOFT,
        )
    }
    // 上と下は、送ったカードの上に重ねる
    p.slab(0.0, 0.0, ww, TOP - 8.0, 0.0, BG);
    p.slab(0.0, hh - foot(t), ww, foot(t), 0.0, BG);
    p.say(true, 22.0, 39.0, 22.0, ww - 44.0, "画面を開く", INK);
    p.say(
        false,
        22.0,
        63.0,
        13.0,
        ww - 44.0,
        "押すと、その機械の画面を開きます",
        SOFT,
    );
    p.button(gear(ww), "設定", false, t.hot == Hit::Set);
    p.button(
        [20.0, hh - 56.0, ww - 40.0, 40.0],
        "＋ 相手を追加",
        t.rows.is_empty(),
        t.hot == Hit::Add,
    );
    if !t.msg.is_empty() {
        let (n, m) = t.msg.split_once('\n').unwrap_or(("開けません", &t.msg));
        p.say(false, 22.0, hh - 90.0, 12.0, ww - 44.0, n, SOFT);
        p.say(false, 22.0, hh - 70.0, 13.0, ww - 44.0, m, 0xb3261e)
    }
}
/// 押した所に何があるか
pub(super) fn hit(t: &Table, (w, h): (usize, usize), k: f32, e: &[u8]) -> Hit {
    let (x, y) = (
        g2(e, 24) as u16 as i16 as f32 / k,
        g2(e, 26) as u16 as i16 as f32 / k,
    );
    let (w, h) = (w as f32 / k, h as f32 / k);
    if let Some(v) = &t.set {
        return if inside(spots(w, h)[5], x, y) {
            Hit::Back
        } else {
            (0..v.len())
                .find(|i| inside(job(w, *i), x, y))
                .map_or(Hit::No, Hit::Job)
        };
    }
    if t.form.is_some() {
        return spots(w, h)
            .iter()
            .zip([
                Hit::No,
                Hit::Copy,
                Hit::Field(0),
                Hit::Field(1),
                Hit::Field(2),
                Hit::Back,
                Hit::Done,
            ])
            .find(|s| inside(*s.0, x, y))
            .map_or(Hit::No, |s| s.1);
    }
    if inside([20.0, h - 56.0, w - 40.0, 40.0], x, y) {
        return Hit::Add;
    }
    if inside(gear(w), x, y) {
        return Hit::Set;
    }
    if y < TOP - 8.0 || y > h - foot(t) || !(20.0..w - 20.0).contains(&x) {
        return Hit::No;
    }
    let v = y - TOP + t.off;
    let i = (v / (CARD + GAP)).floor();
    if v >= 0.0 && v - i * (CARD + GAP) < CARD && (i as usize) < t.rows.len() {
        Hit::Card(i as usize)
    } else {
        Hit::No
    }
}
