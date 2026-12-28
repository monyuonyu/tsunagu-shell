//! ML-KEM-768（FIPS 203）。ブラウザが使う大きさ。tsunagu 本体は 1024 のまま
const K: usize = 3; const DU: usize = 10; const DV: usize = 4; include!("../../core/src/mlkem_body.rs");
