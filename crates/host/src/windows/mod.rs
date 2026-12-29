//! Windows の部品。画面の取り込み（DXGI・GDI）、動画の回路と音（Media Foundation・WASAPI）、窓と通知領域
pub mod board;
#[macro_use]
pub mod late;
#[macro_use]
pub(crate) mod gpu;
pub(crate) mod os;
pub(crate) mod sound;
pub(crate) mod split;
pub mod unfilm;
