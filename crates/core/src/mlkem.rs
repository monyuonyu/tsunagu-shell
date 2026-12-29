//! ML-KEM-1024（FIPS 203）
const K: usize = 4;
const DU: usize = 11;
const DV: usize = 5;
include!("mlkem_body.rs");
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotient() {
        for x in 0..1u32 << 28 {
            if dq(x) != x / Q {
                panic!("{x}")
            }
        }
    }
}
