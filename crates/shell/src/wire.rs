//! 1 通の形。先頭 1 バイトが種類
//! 頼む側 → 動かす側: 0x20 始める（端末か 1・桁 u16・行 u16・命令。空ならいつものシェル） 0x21 打った物 0x22 大きさ 0x23 打ち終わり 0x24 ファイルを置く（大きさ・権限・場所・名前。続きは 0x21） 0x25 ファイルをもらう 0x27 フォルダーを置く（場所・名前。返事は 0x33、続きは 0x21、tree.rs） 0x28 フォルダーをもらう（返事は 0x33、続きは 0x30） 0x26 ポートの受け渡しだけをする（返事は 0x33。続きは 0x40〜0x47、fwd.rs） 0x29 残る命令を始める・見る（keep/。端末か・桁 u16・行 u16・続きの場所 u64・呼び名・命令） 0x2a その一覧 0x2b 止める（呼び名） 0x2f 生きている
//! 動かす側 → 頼む側: 0x30 出力 0x31 誤りの出力 0x32 終わり（番号 i32） 0x33 引き受けた 0x34 もらうファイルの権限（u32。知らない古い相手は読み飛ばす） 0x35 残る命令の出力（次の場所 u64・0x30 か 0x31・中身） 0x2f 生きている
#[derive(Debug, PartialEq)]
pub enum Up {
    Open {
        tty: bool,
        cols: u16,
        rows: u16,
        cmd: String,
    },
    Data(Vec<u8>),
    Size(u16, u16),
    Eof,
    Alive,
    Get(String),
    Put {
        size: u64,
        mode: u32,
        path: String,
        leaf: String,
    },
    PutAll {
        path: String,
        leaf: String,
    },
    GetAll(String),
    Forward,
    Keep(Keep),
    Kept,
    Stop(String),
    Mux(Vec<u8>),
}
/// 残る命令を始める・見る。cmd が空なら、あれば見る・無ければ端末を作る
#[derive(Debug, PartialEq)]
pub struct Keep {
    pub tty: bool,
    pub cols: u16,
    pub rows: u16,
    pub at: u64,
    pub name: String,
    pub cmd: String,
}
pub fn keep(k: &Keep) -> Vec<u8> {
    let (c, r, at) = (
        k.cols.to_le_bytes(),
        k.rows.to_le_bytes(),
        k.at.to_le_bytes(),
    );
    let t = format!("{}\0{}", k.name, k.cmd);
    [&[0x29, k.tty as u8][..], &c, &r, &at, t.as_bytes()].concat()
}
pub fn up(d: &[u8]) -> Option<Up> {
    let u = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]);
    let size = |c: u16, r: u16| (c.clamp(2, 1000), r.clamp(2, 1000));
    Some(match (*d.first()?, d.len()) {
        (0x20, 6..) => {
            let (cols, rows) = size(u(2), u(4));
            let cmd = std::str::from_utf8(&d[6..]).ok()?;
            if cmd.contains('\0') {
                return None;
            }
            Up::Open {
                tty: d[1] == 1,
                cols,
                rows,
                cmd: cmd.into(),
            }
        }
        (0x21, _) => Up::Data(d[1..].to_vec()),
        (0x22, 5) => {
            let (c, r) = size(u(1), u(3));
            Up::Size(c, r)
        }
        (0x23, 1) => Up::Eof,
        (0x25, 2..=4097) => Up::Get(
            std::str::from_utf8(&d[1..])
                .ok()
                .filter(|s| !s.contains('\0'))?
                .into(),
        ),
        (0x24, 14..=8300) => {
            let (a, b) = std::str::from_utf8(&d[13..]).ok()?.split_once('\0')?;
            if b.contains('\0') || b.is_empty() {
                return None;
            }
            Up::Put {
                size: u64::from_le_bytes(d[1..9].try_into().ok()?),
                mode: u32::from_le_bytes(d[9..13].try_into().ok()?),
                path: a.into(),
                leaf: b.into(),
            }
        }
        (0x27, 3..=8300) => {
            let (a, b) = std::str::from_utf8(&d[1..]).ok()?.split_once('\0')?;
            if b.contains('\0') || b.is_empty() {
                return None;
            }
            Up::PutAll {
                path: a.into(),
                leaf: b.into(),
            }
        }
        (0x28, 2..=4097) => Up::GetAll(
            std::str::from_utf8(&d[1..])
                .ok()
                .filter(|s| !s.contains('\0'))?
                .into(),
        ),
        (0x26, 1) => Up::Forward,
        (0x29, 16..) => {
            let (cols, rows) = size(u(2), u(4));
            let (n, c) = std::str::from_utf8(&d[14..]).ok()?.split_once('\0')?;
            if !crate::keep::named(n) || c.contains('\0') {
                return None;
            }
            Up::Keep(Keep {
                tty: d[1] == 1,
                cols,
                rows,
                at: u64::from_le_bytes(d[6..14].try_into().ok()?),
                name: n.into(),
                cmd: c.into(),
            })
        }
        (0x2a, 1) => Up::Kept,
        (0x2b, 2..=200) => {
            let n = std::str::from_utf8(&d[1..]).ok()?;
            Up::Stop(Some(n).filter(|n| crate::keep::named(n))?.into())
        }
        (0x40..=0x47, 5..) => Up::Mux(d.to_vec()),
        (0x2f, 1) => Up::Alive,
        _ => return None,
    })
}
pub fn open(tty: bool, c: u16, r: u16, cmd: &str) -> Vec<u8> {
    [
        &[0x20, tty as u8][..],
        &c.to_le_bytes(),
        &r.to_le_bytes(),
        cmd.as_bytes(),
    ]
    .concat()
}
pub fn size(c: u16, r: u16) -> Vec<u8> {
    [&[0x22][..], &c.to_le_bytes(), &r.to_le_bytes()].concat()
}
pub fn put(n: u64, mode: u32, p: &str, l: &str) -> Vec<u8> {
    [
        &[0x24][..],
        &n.to_le_bytes(),
        &mode.to_le_bytes(),
        p.as_bytes(),
        b"\0",
        l.as_bytes(),
    ]
    .concat()
}
pub fn msg(k: u8, d: &[u8]) -> Vec<u8> {
    [&[k][..], d].concat()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shapes() {
        assert_eq!(
            up(&open(true, 80, 24, "ls 日本")),
            Some(Up::Open {
                tty: true,
                cols: 80,
                rows: 24,
                cmd: "ls 日本".into()
            })
        );
        assert_eq!(
            up(&open(false, 0, 9999, "")),
            Some(Up::Open {
                tty: false,
                cols: 2,
                rows: 1000,
                cmd: "".into()
            })
        );
        assert_eq!(up(&size(100, 50)), Some(Up::Size(100, 50)));
        assert_eq!(up(b"!abc"), Some(Up::Data(b"abc".to_vec())));
        assert_eq!(
            up(b"\x27a\0b"),
            Some(Up::PutAll {
                path: "a".into(),
                leaf: "b".into()
            })
        );
        assert_eq!(up(b"\x28a/b"), Some(Up::GetAll("a/b".into())));
        let k = Keep {
            tty: true,
            cols: 80,
            rows: 24,
            at: 7,
            name: "仕事".into(),
            cmd: "make 日本".into(),
        };
        assert_eq!(up(&keep(&k)), Some(Up::Keep(k)));
        assert_eq!(up("\x2b仕事".as_bytes()), Some(Up::Stop("仕事".into())));
        for b in [
            &b""[..],
            b"\x2b../x",
            b"\x29\x01\x50\x00\x18\x00\0\0\0\0\0\0\0\0../x\0",
            b"\x29\x01\x50\x00\x18\x00\0\0\0\0\0\0\0\0abc",
            b"\x27ab",
            b"\x27a\0",
            b"\x27a\0b\0",
            b"\x28",
            b"\x28a\0",
            b" ",
            b"\x22\x01",
            b"\x23x",
            b"\x99",
            b"\x20\x01\x50\x00\x18\x00\xff",
            b"\x20\x01\x50\x00\x18\x00a\0b",
        ] {
            assert_eq!(up(b), None)
        }
    }
}
