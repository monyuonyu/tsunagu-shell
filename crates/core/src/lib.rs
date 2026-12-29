//! tsunagu の芯。暗号と握手だけ。よその部品は使わない。unsafe は消し込み（wipe）と試験用の C の口だけ
#![deny(unsafe_op_in_unsafe_fn)]
#[cfg(feature = "capi")]
pub mod capi;
pub mod chapoly;
pub mod curve;
pub mod hash;
pub mod mldsa;
pub mod mlkem;
pub mod proto;
/// 使い終わった秘密を消す（最適化で消し飛ばされない書き方）
pub fn wipe<T: Copy + Default>(b: &mut [T]) {
    for x in b {
        unsafe { core::ptr::write_volatile(x, T::default()) }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst)
}
/// 時間で中身が漏れない比べ方
pub fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut x = 0u8;
    for i in 0..a.len() {
        x |= a[i] ^ b[i]
    }
    core::hint::black_box(x) == 0
}
