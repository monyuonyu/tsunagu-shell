//! 相手の絵を、紙に描く所（四角・ずらし・動画）
use super::*;

/// 動画の 1 枚を開いて、紙いっぱいに描く。0 描いた・1 頼らない絵がほしい・2 開けない
pub(crate) fn frame_of(
    p: &Paint,
    f: &Mutex<(Option<Dec>, u32)>,
    hevc: bool,
    key: bool,
    d: &[u8],
) -> u8 {
    let (Ok(mut f), Some(size)) = (
        f.lock(),
        p.lock()
            .ok()
            .and_then(|g| g.as_ref().map(|c| (c.w as usize, c.h as usize))),
    ) else {
        return 2;
    };
    if f.0
        .as_ref()
        .is_none_or(|d| d.hevc != hevc || d.size() != size)
    {
        f.0 = None;
        if !key {
            return 1;
        }
        match Dec::new(hevc, size) {
            Ok(d) => f.0 = Some(d),
            Err(e) => {
                note(&e);
                return 2;
            }
        }
    }
    let r = f.0.as_mut().unwrap().one(d, |s, row| {
        if let Ok(g) = p.lock() {
            if let Some(c) = g
                .as_ref()
                .filter(|c| (c.w as usize, c.h as usize) == size && !c.px.is_null())
            {
                unsafe {
                    GdiFlush();
                    for y in 0..size.1 {
                        std::ptr::copy_nonoverlapping(
                            s.add(y * row),
                            c.px.cast::<u8>().add(y * size.0 * 4),
                            size.0 * 4,
                        )
                    }
                }
            }
        }
    });
    match r {
        Ok(true) => {
            f.1 += 1;
            0
        }
        Ok(false) => 0,
        Err(e) => {
            note(&e);
            f.0 = None;
            2
        }
    }
}
/// 開けなかったわけ（試験用。TSH_NOTE のファイルに書く）
pub(crate) fn note(e: &str) {
    use std::io::Write;
    if let Some(mut f) = std::env::var_os("TSH_NOTE").and_then(|p| {
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(p)
            .ok()
    }) {
        let _ = writeln!(f, "{e}");
    }
}
/// 四角（JPEG）を、GDI+ でほどいて置く
pub(crate) fn tiles(c: &Paper, v: &[(i32, i32, i32, i32, Vec<u8>)]) {
    unsafe {
        let mut g = null_mut();
        if GdipCreateFromHDC(c.dc, &mut g) != 0 {
            return;
        }
        GdipSetCompositingMode(g, 1);
        GdipSetInterpolationMode(g, 5);
        GdipSetPixelOffsetMode(g, 4);
        for (x, y, a, b, d) in v {
            let s = SHCreateMemStream(d.as_ptr(), d.len() as u32);
            if s.is_null() {
                continue;
            }
            let mut i = null_mut();
            if GdipCreateBitmapFromStream(s, &mut i) == 0 {
                GdipDrawImageRectI(g, i, *x, *y, *a, *b);
                GdipDisposeImage(i);
            }
            let rel: unsafe extern "system" fn(P) -> u32 =
                std::mem::transmute(*(*(s as *mut *mut usize)).add(2));
            rel(s);
        }
        GdipDeleteGraphics(g);
        GdiFlush();
    }
}
/// 紙の中の四角を、縦にずらして写す
pub(crate) fn shift(c: &Paper, v: &[[u16; 5]]) {
    unsafe {
        for [x, from, to, w, h] in v.iter().map(|m| m.map(i32::from)) {
            BitBlt(c.dc, x, to, w, h, c.dc, x, from, 0x00cc0020);
        }
        GdiFlush();
    }
}
