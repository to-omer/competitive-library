use super::{magma::*, operations::BitXorOperation, ring::*};

#[codesnip::entry("Gf2_63")]
pub use self::gf2_63::Gf2_63;
#[codesnip::entry("Gf2_63", include("BitXorOperation", "ring"))]
mod gf2_63 {
    use super::*;
    pub enum Gf2_63 {}
    impl Gf2_63 {
        pub const MOD: u64 = 1 << 63;
    }
    impl Magma for Gf2_63 {
        type T = u64;
        fn operate(x: &Self::T, y: &Self::T) -> Self::T {
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("pclmulqdq") {
                // SAFETY: PCLMULQDQ is available on this CPU.
                return unsafe { multiply_pclmul(*x, *y) };
            }
            let x = *x as u128;
            let mut bit = 0u128;
            for i in 0u32..63 {
                if y >> i & 1 != 0 {
                    bit ^= x << i;
                }
            }
            reduce(bit as u64, (bit >> 64) as u64)
        }
    }
    impl Unital for Gf2_63 {
        fn unit() -> Self::T {
            1
        }
    }
    impl Associative for Gf2_63 {}
    impl Commutative for Gf2_63 {}
    impl SemiRing for Gf2_63 {
        type T = u64;
        type Additive = BitXorOperation<u64>;
        type Multiplicative = Self;
    }

    #[inline]
    fn reduce(lo: u64, hi: u64) -> u64 {
        let hi = (hi << 1) | (lo >> 63);
        let lo = lo & (Gf2_63::MOD - 1);
        lo ^ hi ^ (hi << 1)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "pclmulqdq")]
    fn multiply_pclmul(x: u64, y: u64) -> u64 {
        use core::arch::x86_64::{
            _mm_clmulepi64_si128, _mm_cvtsi64_si128, _mm_cvtsi128_si64, _mm_unpackhi_epi64,
        };

        let product =
            _mm_clmulepi64_si128(_mm_cvtsi64_si128(x as i64), _mm_cvtsi64_si128(y as i64), 0);
        let lo = _mm_cvtsi128_si64(product) as u64;
        let hi = _mm_cvtsi128_si64(_mm_unpackhi_epi64(product, product)) as u64;
        reduce(lo, hi)
    }

    #[cfg(test)]
    mod tests {
        use super::Gf2_63;
        use crate::{
            algebra::SemiRing,
            tools::{Xorshift, testutil::integer_pairs},
        };

        #[test]
        fn test_gf2_63_mul() {
            const POLYNOMIAL: u64 = Gf2_63::MOD | 3;
            let mut rng = Xorshift::default();
            let pairs = rng.random_iter((0..Gf2_63::MOD, 0..Gf2_63::MOD));
            for (x, y) in integer_pairs(0..=Gf2_63::MOD - 1).chain(pairs.take(1024)) {
                let mut expected = 0;
                let mut term = x;
                for i in 0..63 {
                    if y >> i & 1 != 0 {
                        expected ^= term;
                    }
                    term <<= 1;
                    if term & Gf2_63::MOD != 0 {
                        term ^= POLYNOMIAL;
                    }
                }
                assert_eq!(Gf2_63::mul(&x, &y), expected, "x={x:#x}, y={y:#x}");
            }
        }
    }
}

#[codesnip::entry("Mersenne61")]
pub use self::mersenne61::Mersenne61;
#[codesnip::entry("Mersenne61", include("ring"))]
mod mersenne61 {
    use super::*;

    pub enum Mersenne61Add {}
    impl Magma for Mersenne61Add {
        type T = u64;
        fn operate(x: &Self::T, y: &Self::T) -> Self::T {
            let mut z = x + y;
            if z >= Mersenne61::MOD {
                z -= Mersenne61::MOD
            }
            z
        }
    }
    impl Unital for Mersenne61Add {
        fn unit() -> Self::T {
            0
        }
    }
    impl Associative for Mersenne61Add {}
    impl Commutative for Mersenne61Add {}
    impl Invertible for Mersenne61Add {
        fn inverse(x: &Self::T) -> Self::T {
            if *x == 0 { 0 } else { Mersenne61::MOD - x }
        }
    }

    pub enum Mersenne61 {}
    impl Mersenne61 {
        pub const MOD: u64 = (1 << 61) - 1; // 2^61 - 1
    }
    impl Magma for Mersenne61 {
        type T = u64;
        fn operate(x: &Self::T, y: &Self::T) -> Self::T {
            let z = *x as u128 * *y as u128;
            Mersenne61Add::operate(&((z >> 61) as _), &(z as u64 & Self::MOD))
        }
    }
    impl Unital for Mersenne61 {
        fn unit() -> Self::T {
            1
        }
    }
    impl Associative for Mersenne61 {}
    impl Commutative for Mersenne61 {}
    impl SemiRing for Mersenne61 {
        type T = u64;
        type Additive = Mersenne61Add;
        type Multiplicative = Self;
    }
}
