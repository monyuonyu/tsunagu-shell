//! 窓への知らせの番号と、中身つきの知らせの送り方。0x8000 からが、自分で決めてよい番号
use super::H;

// 一覧の窓
/// つなぎ終えた（Box<Dialed>）
pub const LIST_DIALED: u32 = 0x8001;
/// 相手の画面を閉じた（Box<String>。わけ。空なら、自分で閉じた）
pub const LIST_BACK: u32 = 0x8002;

// 相手の画面の窓。線の糸から来る
/// 絵の大きさが決まった・変わった（&(幅, 高さ, 名前)。SendMessage で待つ）
pub const VIEW_SIZE: u32 = 0x8001;
/// 絵の四角が変わった（左・上／幅・高さを 16 ビットずつ）
pub const VIEW_DIRTY: u32 = 0x8002;
/// 絵の全部が変わった
pub const VIEW_FRAME: u32 = 0x8003;
/// 知らせ（Box<String>。空なら消す）
pub const VIEW_SAY: u32 = 0x8004;
/// また見えるようになった
pub const VIEW_LIT: u32 = 0x8005;
/// 相手の画面に入れない（Box<String>）
pub const VIEW_DARK: u32 = 0x8006;
/// 線が切れた（Box<String>）
pub const VIEW_END: u32 = 0x8007;
/// 相手のコピー（Box<String>・Box<(Vec<PathBuf>, u16)>・Box<Vec<u8>>）と、受け取れなかったわけ（Box<String>）
pub const VIEW_TEXT: u32 = 0x8008;
pub const VIEW_FILES: u32 = 0x8009;
pub const VIEW_IMAGE: u32 = 0x800a;
pub const VIEW_LOST: u32 = 0x800b;
/// 手元の中身を相手に入れ終えた（1）・入れられなかった（0）
pub const VIEW_GAVE: u32 = 0x800c;
/// 音の口が無くなった
pub const VIEW_MUTE: u32 = 0x800d;
/// 相手の矢印の形（Box<Arrow>）・画面の一覧（いまの番号・枚数）
pub const VIEW_ARROW: u32 = 0x8015;
pub const VIEW_PANES: u32 = 0x8016;

// 試験用（test/windows/win_gui.ps1・win_gui_film_test.py が使うので、番号を変えない）
/// 一覧の相手の数・登録の窓の文を題名に出す・帯を出す・鳴らした音の数・描いた動画の枚数
pub const TEST_ROWS: u32 = 0x8010;
pub const TEST_SAID: u32 = 0x8011;
pub const TEST_BAR: u32 = 0x8012;
pub const TEST_SOUNDS: u32 = 0x8013;
pub const TEST_FRAMES: u32 = 0x8014;

/// 中身つきで知らせる。窓がもう無ければ、中身はここで捨てる
pub fn post_box<T>(h: H, m: u32, v: T) {
    let p = Box::into_raw(Box::new(v));
    unsafe {
        if super::PostMessageW(h, m, 0, p as isize) == 0 {
            drop(Box::from_raw(p))
        }
    }
}
/// post_box の中身を受け取る。T は、送った側と同じでなければならない
pub unsafe fn take_box<T>(l: isize) -> T {
    *Box::from_raw(l as *mut T)
}
