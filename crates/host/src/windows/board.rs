//! Windows のクリップボード（文字・ファイル・画像）。見せる側と窓の両方で使う
use std::{
    ffi::c_void,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    ptr::null_mut,
    time::Duration,
};
use tsunagu_net::png;
type H = isize;
type P = *mut c_void;
#[link(name = "user32")]
extern "system" {
    fn OpenClipboard(h: H) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn GetClipboardData(f: u32) -> H;
    fn SetClipboardData(f: u32, h: H) -> H;
    fn GetClipboardSequenceNumber() -> u32;
    fn CountClipboardFormats() -> i32;
    fn RegisterClipboardFormatW(n: *const u16) -> u32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GlobalLock(h: H) -> P;
    fn GlobalUnlock(h: H) -> i32;
    fn GlobalAlloc(f: u32, n: usize) -> H;
    fn GlobalFree(h: H) -> H;
    fn GlobalSize(h: H) -> usize;
}
#[link(name = "shell32")]
extern "system" {
    fn DragQueryFileW(h: H, i: u32, b: *mut u16, n: u32) -> u32;
}
const DIB: u32 = 8;
const TEXT: u32 = 13;
const FILES: u32 = 15;
/// 一度に扱うファイルの数（引きずって入れるときも）。送る側の上限と同じ
const MANY: u32 = 20_001;
pub enum Got {
    Text(String),
    Files(Vec<PathBuf>),
    /// PNG
    Image(Vec<u8>),
    /// 文字でもファイルでも画像でもない物
    Other,
    /// 空
    No,
    /// ほかのソフトが使っていて、開けない
    Busy,
}
/// 中身が変わるたびに増える番号
pub fn seq() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
/// 開いている間だけ生きる。捨てると閉じる
struct Open;
impl Open {
    /// ほかの物が使っている間は少し待つ。owner は持ち主の窓（無ければ 0）
    fn new(owner: H) -> Option<Open> {
        for _ in 0..20 {
            if unsafe { OpenClipboard(owner) } != 0 {
                return Some(Open);
            }
            std::thread::sleep(Duration::from_millis(25))
        }
        None
    }
    fn part<T>(&self, k: u32, f: impl FnOnce(H, P) -> T) -> Option<T> {
        unsafe {
            let h = GetClipboardData(k);
            let p = if h == 0 { null_mut() } else { GlobalLock(h) };
            if p.is_null() {
                return None;
            }
            let r = f(h, p);
            GlobalUnlock(h);
            Some(r)
        }
    }
    fn put(&self, k: u32, b: &[u8]) -> bool {
        unsafe {
            let h = GlobalAlloc(2, b.len());
            let p = if h == 0 { null_mut() } else { GlobalLock(h) };
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(b.as_ptr(), p.cast(), b.len());
                GlobalUnlock(h);
                if SetClipboardData(k, h) != 0 {
                    return true; // 渡せたら、片づけるのは Windows
                }
            }
            GlobalFree(h);
            false
        }
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}
/// HDROP（ファイルの一覧）の中の場所
pub fn names(h: H) -> Vec<PathBuf> {
    unsafe {
        let n = DragQueryFileW(h, u32::MAX, null_mut(), 0).min(MANY);
        (0..n)
            .map(|i| {
                let mut b = vec![0u16; DragQueryFileW(h, i, null_mut(), 0) as usize + 1];
                let k = DragQueryFileW(h, i, b.as_mut_ptr(), b.len() as u32) as usize;
                PathBuf::from(std::ffi::OsString::from_wide(&b[..k]))
            })
            .collect()
    }
}
fn words(h: H, p: P) -> String {
    let v =
        unsafe { std::slice::from_raw_parts(p.cast::<u16>(), (GlobalSize(h) / 2).min(1 << 20)) };
    let n = v.iter().position(|c| *c == 0).unwrap_or(v.len());
    String::from_utf16_lossy(&v[..n]).replace("\r\n", "\n")
}
/// コピーされているファイル（無ければ空）
pub fn listed(owner: H) -> Vec<PathBuf> {
    Open::new(owner)
        .and_then(|o| o.part(FILES, |h, _| names(h)))
        .unwrap_or_default()
}
pub fn take(owner: H) -> Got {
    let Some(o) = Open::new(owner) else {
        return Got::Busy;
    };
    if let Some(v) = o.part(FILES, |h, _| names(h)).filter(|v| !v.is_empty()) {
        return Got::Files(v);
    }
    if let Some(t) = o.part(TEXT, words) {
        return Got::Text(t);
    }
    let d = o.part(DIB, |h, p| unsafe {
        std::slice::from_raw_parts(p.cast::<u8>(), GlobalSize(h)).to_vec()
    });
    let empty = unsafe { CountClipboardFormats() } == 0;
    drop(o); // PNG を作るのは、閉じてから（ほかのソフトを待たせない）
    match d.and_then(|d| png::from_dib(&d)) {
        Some((w, h, p)) => Got::Image(png::encode(w, h, &p)),
        None if empty => Got::No,
        None => Got::Other,
    }
}
/// 中身を入れ替える。最初の 1 つが入れば成功（あとの物は、古いアプリなどのための別の形）
fn set(owner: H, v: &[(u32, Vec<u8>)]) -> bool {
    let Some(o) = Open::new(owner) else {
        return false;
    };
    unsafe { EmptyClipboard() };
    let ok = o.put(v[0].0, &v[0].1);
    for (k, b) in &v[1..] {
        o.put(*k, b);
    }
    ok
}
fn named(s: &str) -> u32 {
    let n: Vec<u16> = s.encode_utf16().chain([0]).collect();
    unsafe { RegisterClipboardFormatW(n.as_ptr()) }
}
pub fn text(owner: H, t: &str) -> bool {
    let t = t.replace('\0', "").replace("\r\n", "\n");
    let b = t
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .flat_map(|c| c.to_le_bytes())
        .collect();
    set(owner, &[(TEXT, b)])
}
/// 画像（PNG）。PNG を知らないアプリのために、昔からの形でも入れる
pub fn image(owner: H, p: &[u8]) -> bool {
    let Some((w, h, px)) = png::decode(p) else {
        return false;
    };
    set(
        owner,
        &[(DIB, png::to_dib(w, h, &px)), (named("PNG"), p.to_vec())],
    )
}
/// エクスプローラーでコピーしたのと同じ形で入れる
pub fn files(owner: H, v: &[PathBuf]) -> bool {
    let mut b: Vec<u8> = [20u32, 0, 0, 0, 1]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    for p in v {
        for c in p.as_os_str().encode_wide().chain([0]) {
            b.extend_from_slice(&c.to_le_bytes())
        }
    }
    b.extend_from_slice(&[0, 0]);
    let copy = 1u32.to_le_bytes().to_vec();
    set(owner, &[(FILES, b), (named("Preferred DropEffect"), copy)])
}
