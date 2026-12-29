//! フォルダーを 1 つの zip にまとめる（縮めない。名前は UTF-8）。リンクと特別なファイルは入れない
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::Path,
    time::UNIX_EPOCH,
};
use tsunagu_net::png::crc_more;
const MOST: u64 = 2 << 30;
fn date(t: i64) -> u32 {
    let d = t.div_euclid(86400) + 719_468;
    let e = d.div_euclid(146_097);
    let a = d - e * 146_097;
    let y = (a - a / 1460 + a / 36524 - a / 146_096) / 365;
    let n = a - (365 * y + y / 4 - y / 100);
    let m = (5 * n + 2) / 153;
    let day = n - (153 * m + 2) / 5 + 1;
    let m = if m < 10 { m + 3 } else { m - 9 };
    let y = y + e * 400 + (m <= 2) as i64;
    if y < 1980 {
        return 0x21_0000;
    }
    let s = t.rem_euclid(86400);
    (((y - 1980).min(127) << 9 | m << 5 | day) as u32) << 16
        | (s / 3600 << 11 | s / 60 % 60 << 5 | s % 60 / 2) as u32
}
/// root の中身を、「root の名前/…」で。返すのは、入れなかった物の数
pub fn pack(root: &Path, to: File) -> io::Result<u32> {
    let mut w = BufWriter::new(to);
    let (mut at, mut n, mut skip, mut cd) = (0u64, 0u32, 0u32, Vec::new());
    let top = root
        .file_name()
        .map_or("folder".into(), |n| n.to_string_lossy().into_owned());
    let mut todo = vec![(root.to_owned(), top)];
    let big = || io::Error::other("大きすぎます（2 GB か 6 万個まで）");
    while let Some((p, name)) = todo.pop() {
        // 中のつながりは追わないが、頼まれたフォルダーそのものがつながりなら、その先を入れる
        let m = if p == root {
            fs::metadata(&p)
        } else {
            fs::symlink_metadata(&p)
        };
        let Ok(m) = m else {
            skip += 1;
            continue;
        };
        let dir = m.is_dir();
        if !dir && !m.is_file() || name.len() > 60_000 {
            skip += 1;
            continue;
        }
        let mut f = if dir {
            None
        } else {
            match File::open(&p) {
                Ok(f) => Some(f),
                Err(_) => {
                    skip += 1;
                    continue;
                }
            }
        };
        let name1 = if dir {
            format!("{name}/")
        } else {
            name.clone()
        };
        let t = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        let t = date(t + crate::os::zone(t));
        n += 1;
        if n > 60_000 {
            return Err(big());
        }
        w.write_all(
            &[
                &b"PK\x03\x04\x14\x00\x08\x08\x00\x00"[..],
                &t.to_le_bytes(),
                &[0; 12],
                &(name1.len() as u16).to_le_bytes(),
                &[0, 0],
                name1.as_bytes(),
            ]
            .concat(),
        )?;
        let head = at;
        at += 30 + name1.len() as u64;
        let (mut crc, mut size) = (0u32, 0u64);
        if let Some(f) = &mut f {
            let mut b = vec![0; 1 << 16];
            loop {
                let k = f.read(&mut b)?;
                if k == 0 {
                    break;
                }
                crc = crc_more(crc, &b[..k]);
                size += k as u64;
                if at + size > MOST {
                    return Err(big());
                }
                w.write_all(&b[..k])?
            }
        }
        at += size;
        w.write_all(
            &[
                &b"PK\x07\x08"[..],
                &crc.to_le_bytes(),
                &(size as u32).to_le_bytes(),
                &(size as u32).to_le_bytes(),
            ]
            .concat(),
        )?;
        at += 16;
        cd.extend_from_slice(
            &[
                &b"PK\x01\x02\x14\x00\x14\x00\x08\x08\x00\x00"[..],
                &t.to_le_bytes(),
                &crc.to_le_bytes(),
                &(size as u32).to_le_bytes(),
                &(size as u32).to_le_bytes(),
                &(name1.len() as u16).to_le_bytes(),
                &[0; 8],
                &(if dir { 0x10u32 } else { 0 }).to_le_bytes(),
                &(head as u32).to_le_bytes(),
                name1.as_bytes(),
            ]
            .concat(),
        );
        if dir {
            match fs::read_dir(&p) {
                Ok(r) => {
                    let mut v: Vec<_> = r.flatten().map(|e| e.file_name()).collect();
                    v.sort();
                    for e in v.into_iter().rev() {
                        let e2 = e.to_string_lossy();
                        todo.push((p.join(&e), format!("{name}/{e2}")))
                    }
                }
                Err(_) => skip += 1,
            }
        }
    }
    w.write_all(&cd)?;
    w.write_all(
        &[
            &b"PK\x05\x06\0\0\0\0"[..],
            &(n as u16).to_le_bytes(),
            &(n as u16).to_le_bytes(),
            &(cd.len() as u32).to_le_bytes(),
            &(at as u32).to_le_bytes(),
            &[0, 0],
        ]
        .concat(),
    )?;
    w.flush()?;
    Ok(skip)
}
#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::date(0), 0x21_0000);
        assert_eq!(
            super::date(1_798_384_800),
            ((2026 - 1980) << 9 | 12 << 5 | 27) << 16 | 15 << 11 | 20 << 5
        );
        assert_eq!(
            super::date(951_782_399),
            ((2000 - 1980) << 9 | 2 << 5 | 28) << 16 | 23 << 11 | 59 << 5 | 29
        )
    }
}
