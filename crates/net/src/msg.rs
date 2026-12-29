//! 画面の 1 通の形（docs/protocol.md）。端末からの操作と、機械からの絵・画面の一覧・矢印
use super::*;

/// 携帯 → 機械
#[derive(Debug, PartialEq)]
pub enum In {
    /// 見せる画面を選ぶ（0 から。ALL なら全部を並べて）
    Pick(u8),
    Ack(u32),
    Move(u16, u16),
    Button(u8, bool),
    Wheel(i16, i16),
    Key(u16, bool),
    Text(String),
    Quality(u8),
    /// 相手のクリップボードに入れる
    Clip(String),
    /// 相手のクリップボードをもらう（true なら、これから変わるのを少し待つ）
    Want(bool),
    /// Want(true) と同じだが、フォルダーは名前だけ（大きさ -1）。zip は作らない。知らない古い相手は Want(true) として答える
    Names,
    /// ファイルを送る: 大きさと名前、中身、全部終わり
    Begin(u64, String),
    Data(Vec<u8>),
    End,
    /// 送った 1 つは PNG の画像。ファイルではなく、画像としてクリップボードに入れる
    EndPic,
    /// 一覧の何番目を、どこから
    Fetch(u16, u64),
    /// 押している間の合図。途切れたら、押したままの物を全部離す
    Beat,
    Free,
    /// 端末にできること（下の CAN_…）
    Can(u8),
    /// 動画がつながらなくなった。前に頼らない絵から始めてほしい
    Key0,
    /// 絵が届いた（まだ描いていない）
    Got(u32),
    /// いまの場所から、これだけ動かす（ゲームの視点）
    Nudge(i16, i16),
}
/// 矢印を自分で描ける・中身をずらせる
pub const CAN_CURSOR: u8 = 1;
pub const CAN_SHIFT: u8 = 2;
/// 小さく送った四角を、元の大きさに伸ばして描ける（回線に合わせて粗く送ってよい）
pub const CAN_ROUGH: u8 = 4;
/// 動画（H.264・H.265。どちらも 1 枚ずつの Annex B）を開ける
pub const CAN_H264: u8 = 8;
pub const CAN_HEVC: u8 = 16;
/// 届いた合図（Got）を、描き終わった合図（Ack）とは別に、すぐ返す
pub const CAN_GOT: u8 = 32;
/// 音を送ってほしい（12 ‖ AAC-LC の 1 枠。48000 回・左右 2 つ）
pub const CAN_SOUND: u8 = 64;
/// 自作の縮め方の音も鳴らせる（13 ‖ wave.rs の 1 通）。CAN_SOUND が無ければ、こちらだけ
pub const CAN_WAVE: u8 = 128;
/// クリップボードで渡せる大きさ（文字だけ）
pub const CLIP: usize = 256 << 10;
pub fn parse(d: &[u8]) -> Option<In> {
    let u = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]);
    Some(match (d.first()?, d.len()) {
        (0x22, 2) => In::Pick(d[1]),
        (0x10, 5) => In::Ack(u32::from_le_bytes(d[1..5].try_into().ok()?)),
        (0x11, 5) => In::Move(u(1), u(3)),
        (0x12, 3) if d[1] < 3 => In::Button(d[1], d[2] != 0),
        (0x13, 5) => In::Wheel(u(1) as i16, u(3) as i16),
        (0x14, 4) => In::Key(u(1), d[3] != 0),
        (0x15, 2..=4001) => In::Text(std::str::from_utf8(&d[1..]).ok()?.to_owned()),
        (0x16, 2) => In::Quality(d[1].clamp(20, 95)),
        (0x17, 2..) if d.len() <= CLIP + 1 => {
            In::Clip(std::str::from_utf8(&d[1..]).ok()?.to_owned())
        }
        (0x18, 1) => In::Want(false),
        (0x18, 2) if d[1] == 2 => In::Names,
        (0x18, 2) => In::Want(true),
        (0x19, 10..=2000) => In::Begin(
            u64::from_le_bytes(d[1..9].try_into().ok()?),
            std::str::from_utf8(&d[9..]).ok()?.to_owned(),
        ),
        (0x1a, 2..=200_001) => In::Data(d[1..].to_vec()),
        (0x1b, 1) => In::End,
        (0x1b, 2) => In::EndPic,
        (0x1d, 1) => In::Beat,
        (0x1d, 2) => In::Free,
        (0x1e, 2) => In::Can(d[1]),
        (0x1f, 1) => In::Key0,
        (0x21, 5) => In::Nudge(u(1) as i16, u(3) as i16),
        (0x20, 5) => In::Got(u32::from_le_bytes(d[1..5].try_into().ok()?)),
        (0x1c, 11) => In::Fetch(u(1), u64::from_le_bytes(d[3..11].try_into().ok()?)),
        _ => return None,
    })
}
pub struct Tile {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub jpg: Vec<u8>,
}
pub fn hello(w: u16, h: u16, name: &str) -> Vec<u8> {
    [
        &[1u8][..],
        &w.to_le_bytes(),
        &h.to_le_bytes(),
        name.as_bytes(),
    ]
    .concat()
}
/// 画面 1 枚。場所は、並べたときの左上（主の画面が 0, 0 とは限らない。左や上にあれば負）
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pane {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub main: bool,
}
/// 全部の画面
pub const ALL: u8 = 255;
/// まだ選んでいない（主の画面）
pub const MAIN: u8 = 254;
/// 画面の一覧: 14 ‖ いま見せている番号（ALL なら全部） ‖ 枚数 ‖ 1 枚ごとに 左 i16・上 i16・幅 u16・高さ u16・主か。知らない端末は読み飛ばす
pub fn panes(now: u8, v: &[Pane]) -> Vec<u8> {
    let v = &v[..v.len().min(16)];
    let mut o = vec![14, now, v.len() as u8];
    for p in v {
        o.extend((p.x.clamp(-32768, 32767) as i16).to_le_bytes());
        o.extend((p.y.clamp(-32768, 32767) as i16).to_le_bytes());
        o.extend((p.w.min(65535) as u16).to_le_bytes());
        o.extend((p.h.min(65535) as u16).to_le_bytes());
        o.push(p.main as u8)
    }
    o
}
pub fn unpanes(d: &[u8]) -> Option<(u8, Vec<Pane>)> {
    if d.len() < 3 || d[0] != 14 || d.len() != 3 + d[2] as usize * 9 {
        return None;
    }
    let i = |c: &[u8], k: usize| i16::from_le_bytes([c[k], c[k + 1]]) as i32;
    let u = |c: &[u8], k: usize| u16::from_le_bytes([c[k], c[k + 1]]) as u32;
    Some((
        d[1],
        d[3..]
            .chunks_exact(9)
            .map(|c| Pane {
                x: i(c, 0),
                y: i(c, 2),
                w: u(c, 4),
                h: u(c, 6),
                main: c[8] != 0,
            })
            .collect(),
    ))
}
/// 全部を囲む四角（左・上・幅・高さ）
pub fn bounds(v: &[Pane]) -> (i32, i32, u32, u32) {
    let (l, t) = (
        v.iter().map(|p| p.x).min().unwrap_or(0),
        v.iter().map(|p| p.y).min().unwrap_or(0),
    );
    let (r, b) = (
        v.iter().map(|p| p.x + p.w as i32).max().unwrap_or(0),
        v.iter().map(|p| p.y + p.h as i32).max().unwrap_or(0),
    );
    (l, t, (r - l) as u32, (b - t) as u32)
}
/// 選ばれた番号から、実際に見せる番号と場所。無くなった画面を選んでいたら主の画面、1 枚しか無ければ「全部」もその 1 枚
pub fn place(pick: u8, v: &[Pane]) -> (u8, (i32, i32, u32, u32)) {
    if pick == ALL && v.len() > 1 {
        return (ALL, bounds(v));
    }
    let k = if (pick as usize) < v.len() {
        pick as usize
    } else {
        v.iter().position(|p| p.main).unwrap_or(0)
    };
    (
        k as u8,
        v.get(k).map_or((0, 0, 0, 0), |p| (p.x, p.y, p.w, p.h)),
    )
}
#[cfg(test)]
mod screens {
    use super::*;
    #[test]
    fn list() {
        let v = vec![
            Pane {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
                main: true,
            },
            Pane {
                x: -1280,
                y: 56,
                w: 1280,
                h: 1024,
                main: false,
            },
            Pane {
                x: 1920,
                y: -400,
                w: 1080,
                h: 1920,
                main: false,
            },
        ];
        assert_eq!(unpanes(&panes(1, &v)), Some((1, v.clone())));
        assert_eq!(bounds(&v), (-1280, -400, 4280, 1920));
        assert_eq!(place(MAIN, &v), (0, (0, 0, 1920, 1080)));
        assert_eq!(place(2, &v), (2, (1920, -400, 1080, 1920)));
        assert_eq!(place(7, &v).0, 0);
        assert_eq!(place(ALL, &v), (ALL, bounds(&v)));
        assert_eq!(place(ALL, &v[1..2]), (0, (-1280, 56, 1280, 1024)));
        assert_eq!(place(ALL, &[]), (0, (0, 0, 0, 0)));
        assert!(unpanes(&panes(1, &v)[..20]).is_none());
        assert_eq!(parse(&[0x22, 255]), Some(In::Pick(ALL)))
    }
}
pub fn frame(seq: u32, t: &[Tile]) -> Vec<u8> {
    let mut o = vec![2];
    o.extend_from_slice(&seq.to_le_bytes());
    for t in t {
        for v in [t.x, t.y, t.w, t.h] {
            o.extend_from_slice(&v.to_le_bytes())
        }
        o.extend_from_slice(&(t.jpg.len() as u32).to_le_bytes());
        o.extend_from_slice(&t.jpg)
    }
    o
}

/// 絵の 1 通（端末が CAN_SHIFT を持つとき）: 10 ‖ 通し番号 4 ‖ ずらしの数 u8 ‖ ずらし（左・元の上・先の上・幅・高さ。u16 ずつ） ‖ あとは frame と同じ四角の列
pub fn frame2(seq: u32, m: &[Shift], t: &[Tile]) -> Vec<u8> {
    let mut o = vec![10];
    o.extend_from_slice(&seq.to_le_bytes());
    o.push(m.len() as u8);
    for m in m {
        for v in [m.x, m.from, m.to, m.w, m.h] {
            o.extend_from_slice(&v.to_le_bytes())
        }
    }
    o.extend_from_slice(&frame(0, t)[5..]);
    o
}
/// 動画の 1 枚: 11 ‖ 通し番号 4 ‖ 種類（0 = H.264、1 = H.265） ‖ 前に頼らない絵か ‖ 中身。端末は画面いっぱいに伸ばして描く
pub fn film(seq: u32, hevc: bool, key: bool, d: &[u8]) -> Vec<u8> {
    [&[11u8][..], &seq.to_le_bytes(), &[hevc as u8, key as u8], d].concat()
}
/// 矢印の場所（見えないときは show = 0）と形（基準の点・幅・高さ・RGBA）
pub fn cursor(x: i32, y: i32, show: bool) -> Vec<u8> {
    [
        &[8u8][..],
        &(x.clamp(-999, 32000) as i16).to_le_bytes(),
        &(y.clamp(-999, 32000) as i16).to_le_bytes(),
        &[show as u8],
    ]
    .concat()
}
pub struct Arrow {
    pub hx: u16,
    pub hy: u16,
    pub w: u16,
    pub h: u16,
    pub px: Vec<u8>,
}
pub fn arrow(a: &Arrow) -> Vec<u8> {
    [
        &[9u8][..],
        &a.hx.to_le_bytes(),
        &a.hy.to_le_bytes(),
        &a.w.to_le_bytes(),
        &a.h.to_le_bytes(),
        &a.px,
    ]
    .concat()
}
