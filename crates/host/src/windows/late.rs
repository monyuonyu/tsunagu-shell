//! 無い Windows もある部品は、使うときに読み込む。exe に「必ず要る」と書いてしまうと、Media Foundation の無い Windows（N 版・Server）では、命令だけ使いたいときも起動しない
use std::ffi::c_void;
pub fn find(dll: &str, name: &str) -> usize {
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(n: *const u16, f: isize, k: u32) -> isize;
        fn GetProcAddress(h: isize, n: *const u8) -> *mut c_void;
    }
    let d: Vec<u16> = dll.encode_utf16().chain([0]).collect();
    let n = [name.as_bytes(), &[0]].concat();
    unsafe {
        let h = LoadLibraryExW(d.as_ptr(), 0, 0x800);
        if h == 0 {
            0
        } else {
            GetProcAddress(h, n.as_ptr()) as usize
        }
    }
} // 0x800＝System32 からだけ
/// 同じ名前の関数を作る。部品が無ければ、呼んだときに $miss を返す
#[macro_export]
macro_rules! late { ($dll:literal, $miss:expr; $(fn $n:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => { $(#[allow(non_snake_case, clippy::missing_safety_doc)] pub unsafe fn $n($($a: $t),*) -> $r { static F: std::sync::OnceLock<usize> = std::sync::OnceLock::new(); let f = *F.get_or_init(|| $crate::late::find($dll, stringify!($n))); if f == 0 { return $miss } let f: unsafe extern "system" fn($($t),*) -> $r = std::mem::transmute(f); f($($a),*) })* } }
use crate::gpu::{Guid, Hr, P};
const NONE: Hr = 0x8000_4001_u32 as i32;
late! { "mfplat.dll", NONE; fn MFStartup(v: u32, f: u32) -> Hr; fn MFCreateDXGIDeviceManager(t: *mut u32, m: *mut P) -> Hr; fn MFCreateMediaType(t: *mut P) -> Hr; fn MFCreateSample(s: *mut P) -> Hr; fn MFCreateMemoryBuffer(n: u32, b: *mut P) -> Hr; fn MFCreateDXGISurfaceBuffer(i: *const Guid, t: P, n: u32, b: i32, o: *mut P) -> Hr; fn MFTEnumEx(c: Guid, f: u32, i: *const [Guid; 2], o: *const [Guid; 2], a: *mut *mut P, n: *mut u32) -> Hr; }
late! { "d3d11.dll", NONE; fn D3D11CreateDevice(a: P, t: u32, s: P, f: u32, l: *const u32, n: u32, v: u32, d: *mut P, o: *mut u32, c: *mut P) -> Hr; }
late! { "dxgi.dll", NONE; fn CreateDXGIFactory1(i: *const Guid, f: *mut P) -> Hr; }
