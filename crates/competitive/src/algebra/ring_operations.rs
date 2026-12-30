use super::{BitXorOperation, Bounded, MaxOperation, MinOperation, Zero, magma::*, ring::*};
use crate::{algorithm::baby_step_giant_step, math::solve_simultaneous_linear_congruence};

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
            multiply(*x, *y)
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

        fn dot_product(x: &[u64], y: &[u64]) -> u64 {
            assert_eq!(x.len(), y.len());
            let pairs = x.iter().copied().zip(y.iter().copied());
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("pclmulqdq") {
                // SAFETY: PCLMULQDQ is available on this CPU.
                return unsafe { sum_pclmul(pairs) };
            }
            pairs.fold(0, |s, (x, y)| s ^ multiply(x, y))
        }
    }

    fn multiply(x: u64, y: u64) -> u64 {
        let x = x as u128;
        let mut bit = 0u128;
        for i in 0u32..63 {
            if y >> i & 1 != 0 {
                bit ^= x << i;
            }
        }
        reduce(bit as u64, (bit >> 64) as u64)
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
        // Keep the iterator inside the target-feature boundary so the operands stay in registers.
        sum_pclmul(std::iter::once((x, y)))
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "pclmulqdq")]
    #[inline]
    fn sum_pclmul(pairs: impl Iterator<Item = (u64, u64)>) -> u64 {
        use core::arch::x86_64::{
            _mm_clmulepi64_si128, _mm_cvtsi64_si128, _mm_cvtsi128_si64, _mm_setzero_si128,
            _mm_unpackhi_epi64, _mm_xor_si128,
        };

        // Reduction is linear over GF(2), so it can follow the entire sum.
        let mut product = _mm_setzero_si128();
        for (x, y) in pairs {
            let term =
                _mm_clmulepi64_si128(_mm_cvtsi64_si128(x as i64), _mm_cvtsi64_si128(y as i64), 0);
            product = _mm_xor_si128(product, term);
        }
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

        #[test]
        fn test_dot_product() {
            let mut rng = Xorshift::default();
            for n in (0..=33).chain([63, 64, 65, 127, 128, 129]) {
                for _ in 0..256 {
                    let x: Vec<u64> = rng.random_iter(0..Gf2_63::MOD).take(n).collect();
                    let y: Vec<u64> = rng.random_iter(0..Gf2_63::MOD).take(n).collect();
                    let expected = x.iter().zip(&y).fold(0, |s, (a, b)| s ^ Gf2_63::mul(a, b));
                    assert_eq!(Gf2_63::dot_product(&x, &y), expected);
                }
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

        fn dot_product(x: &[u64], y: &[u64]) -> u64 {
            assert_eq!(x.len(), y.len());
            let mut sum = 0u128;
            // 64 * (2^61 - 2)^2 leaves room for the folded sum below 2^68.
            for (x, y) in x.chunks(64).zip(y.chunks(64)) {
                let part: u128 = x
                    .iter()
                    .zip(y)
                    .map(|(&x, &y)| u128::from(x) * u128::from(y))
                    .sum();
                sum += part;
                sum = (sum >> 61) + (sum & u128::from(Self::MOD));
            }
            let z = (sum >> 61) as u64 + (sum as u64 & Self::MOD);
            z.min(z.wrapping_sub(Self::MOD))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::tools::Xorshift;

        #[test]
        fn test_dot_product() {
            let mut rng = Xorshift::default();
            let m = Mersenne61::MOD;
            assert_eq!(Mersenne61::dot_product(&[1, m - 1], &[1, 1]), 0);
            for n in [0, 1, 64, 65, 1024] {
                let max = vec![m - 1; n];
                assert_eq!(Mersenne61::dot_product(&max, &max), n as u64);
                for _ in 0..1024 {
                    let x: Vec<u64> = rng.random_iter(0..m).take(n).collect();
                    let y: Vec<u64> = rng.random_iter(0..m).take(n).collect();
                    let expected = x.iter().zip(&y).fold(0u128, |acc, (&x, &y)| {
                        (acc + u128::from(x) * u128::from(y)) % u128::from(m)
                    });
                    assert_eq!(Mersenne61::dot_product(&x, &y), expected as u64);
                }
            }
        }
    }
}

#[codesnip::entry("Nimber64")]
pub use self::nimber::Nimber64;
#[codesnip::entry("Nimber64", include("BitXorOperation", "ring"))]
mod nimber {
    use super::*;

    pub enum Nimber64 {}

    impl Magma for Nimber64 {
        type T = u64;
        #[inline]
        fn operate(x: &u64, y: &u64) -> u64 {
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("pclmulqdq") {
                // SAFETY: The CPU supports carry-less multiplication.
                return unsafe { multiply_pclmul(*x, *y) };
            }
            multiply(*x, *y)
        }
    }

    impl Unital for Nimber64 {
        fn unit() -> u64 {
            1
        }
    }
    impl Associative for Nimber64 {}
    impl Commutative for Nimber64 {}
    impl Invertible for Nimber64 {
        fn inverse(x: &u64) -> u64 {
            assert_ne!(*x, 0);
            Self::pow(*x, u64::MAX - 1)
        }
    }
    impl SemiRing for Nimber64 {
        type T = u64;
        type Additive = BitXorOperation<u64>;
        type Multiplicative = Self;
    }

    impl Nimber64 {
        pub fn sqrt(a: u64) -> u64 {
            Self::pow(a, 1u64 << 63)
        }

        /// Distinct roots of ax² + bx + c. None means every element.
        pub fn solve_quadratic(a: u64, b: u64, c: u64) -> Option<Vec<u64>> {
            let mul = |x, y| Self::operate(&x, &y);
            if a == 0 {
                if b != 0 {
                    return Some(vec![mul(c, Self::inverse(&b))]);
                }
                return (c != 0).then(Vec::new);
            }
            if b == 0 {
                return Some(vec![Self::sqrt(mul(c, Self::inverse(&a)))]);
            }
            // With x = (b/a)y, the equation becomes y² + y = ac/b².
            let scale = mul(b, Self::inverse(&a));
            let mut t = mul(c, Self::inverse(&mul(scale, b)));
            // The trace is the top bit. Omit the kernel vector 1 and use
            // the other 63 basis vectors to span the trace-zero subspace.
            if t >> 63 != 0 {
                return Some(Vec::new());
            }
            let mut map = std::array::from_fn(|i| (1u64 << i) << 1);
            let mut columns = map.map(|y| mul(y, y) ^ y);
            eliminate(&mut columns, &mut map);
            let mut y = 0;
            for i in (0..64).rev() {
                if columns[i] != 0 && t & (1 << i) != 0 {
                    t ^= columns[i];
                    y ^= map[i];
                }
            }
            let x = mul(scale, y);
            Some(vec![x, x ^ scale])
        }
    }

    fn eliminate(columns: &mut [u64; 64], map: &mut [u64; 64]) {
        for i in (0..64).rev() {
            let Some(j) = (0..=i).find(|&j| columns[j] >> i & 1 != 0) else {
                continue;
            };
            columns.swap(i, j);
            map.swap(i, j);
            for j in 0..64 {
                if i != j && columns[j] >> i & 1 != 0 {
                    columns[j] ^= columns[i];
                    map[j] ^= map[i];
                }
            }
        }
    }

    struct Basis {
        to_poly: [[u64; 256]; 8],
        to_nim: [[u64; 256]; 8],
        modulus: u64,
        #[cfg(target_arch = "x86_64")]
        reciprocal: u64,
    }

    static BASIS: std::sync::LazyLock<Basis> = std::sync::LazyLock::new(|| {
        // In each quadratic extension t² = t + 2^(half - 1).
        fn tower(a: u64, b: u64, half: u32) -> u64 {
            if a < 2 || b < 2 {
                return a * b;
            }
            let mask = (1 << half) - 1;
            let (x, y) = (a & mask, a >> half);
            let (u, v) = (b & mask, b >> half);
            let low = tower(x, u, half / 2);
            let high = tower(y, v, half / 2);
            let mixed = tower(x ^ y, u ^ v, half / 2) ^ low;
            low ^ tower(high, 1 << (half - 1), half / 2) ^ (mixed << half)
        }
        fn tables(columns: [u64; 64]) -> [[u64; 256]; 8] {
            std::array::from_fn(|i| {
                let mut row = [0; 256];
                for x in 1usize..256 {
                    row[x] = row[x & (x - 1)] ^ columns[i * 8 + x.trailing_zeros() as usize];
                }
                row
            })
        }
        // 2^32 lies outside the unique subfield of degree 32, so its first
        // 64 powers form a basis. The next power gives the reduction polynomial.
        let mut x = 1;
        let mut columns = std::array::from_fn(|_| {
            let y = x;
            x = tower(x, 1 << 32, 32);
            y
        });
        let to_nim = tables(columns);
        let mut inverse = std::array::from_fn(|i| 1 << i);
        eliminate(&mut columns, &mut inverse);
        let to_poly = tables(inverse);
        let modulus = transform(&to_poly, x);
        #[cfg(target_arch = "x86_64")]
        let reciprocal = {
            let (mut r, mut q) = (modulus, 0);
            for _ in 0..64 {
                q = (q << 1) | (r >> 63);
                r = (r << 1) ^ if r >> 63 == 0 { 0 } else { modulus };
            }
            q
        };
        Basis {
            to_nim,
            to_poly,
            modulus,
            #[cfg(target_arch = "x86_64")]
            reciprocal,
        }
    });

    #[inline]
    fn transform(table: &[[u64; 256]; 8], x: u64) -> u64 {
        let mut y = 0;
        for (row, byte) in table.iter().zip(x.to_le_bytes()) {
            y ^= row[byte as usize];
        }
        y
    }

    fn multiply(a: u64, b: u64) -> u64 {
        let basis = &*BASIS;
        let mut a = transform(&basis.to_poly, a);
        let mut b = transform(&basis.to_poly, b);
        let mut c = 0;
        while b != 0 {
            if b & 1 != 0 {
                c ^= a;
            }
            a = (a << 1) ^ if a >> 63 == 0 { 0 } else { basis.modulus };
            b >>= 1;
        }
        transform(&basis.to_nim, c)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "pclmulqdq")]
    fn multiply_pclmul(a: u64, b: u64) -> u64 {
        use std::arch::x86_64::*;
        let basis = &*BASIS;
        let x = _mm_cvtsi64_si128(transform(&basis.to_poly, a) as i64);
        let y = _mm_cvtsi64_si128(transform(&basis.to_poly, b) as i64);
        let product = _mm_clmulepi64_si128(x, y, 0);
        let reciprocal = _mm_cvtsi64_si128(basis.reciprocal as i64);
        let q = _mm_xor_si128(product, _mm_clmulepi64_si128(product, reciprocal, 1));
        let modulus = _mm_cvtsi64_si128(basis.modulus as i64);
        let r = _mm_xor_si128(product, _mm_clmulepi64_si128(q, modulus, 1));
        transform(&basis.to_nim, _mm_cvtsi128_si64(r) as u64)
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::tools::{
            Xorshift,
            testutil::{integer_cases, integer_pairs},
        };

        #[test]
        fn test_nim_product() {
            let mut table = [[0u64; 64]; 64];
            for x in 0..64 {
                for y in 0..64 {
                    let mut used = [false; 256];
                    for i in 0..x {
                        for j in 0..y {
                            used[(table[i][y] ^ table[x][j] ^ table[i][j]) as usize] = true;
                        }
                    }
                    table[x][y] = used.iter().position(|&v| !v).unwrap() as u64;
                    assert_eq!(Nimber64::operate(&(x as u64), &(y as u64)), table[x][y]);
                }
            }
            let mut rng = Xorshift::default();
            for (a, b, c) in integer_pairs(0..=u64::MAX)
                .map(|(a, b)| (a, b, !a))
                .chain(rng.random_iter((.., .., ..)).take(100_000))
            {
                let mul = Nimber64::operate;
                assert_eq!(mul(&a, &b), multiply(a, b));
                assert_eq!(mul(&a, &b), mul(&b, &a));
                assert_eq!(mul(&a, &(b ^ c)), mul(&a, &b) ^ mul(&a, &c));
                assert_eq!(mul(&mul(&a, &b), &c), mul(&a, &mul(&b, &c)));
            }
        }

        #[test]
        fn test_nim_roots() {
            let mut rng = Xorshift::default();
            for a in integer_cases(0..=u64::MAX).chain(rng.random_iter(..).take(4096)) {
                if a != 0 {
                    assert_eq!(Nimber64::operate(&a, &Nimber64::inverse(&a)), 1);
                }
                let x = Nimber64::sqrt(a);
                assert_eq!(Nimber64::operate(&x, &x), a);
            }
        }

        #[test]
        fn test_nim_quadratic() {
            let mul = |x, y| Nimber64::operate(&x, &y);
            let table: Vec<Vec<u64>> = (0..256)
                .map(|x| (0..256).map(|y| mul(x, y)).collect())
                .collect();
            let small = |x: u64, y: u64| table[x as usize][y as usize];
            // Quadratics with coefficients below 16 split below 256.
            for a in 0..16 {
                for b in 0..16 {
                    for c in 0..16 {
                        let expected: Vec<_> = (0..256)
                            .filter(|&x| small(small(a, x) ^ b, x) == c)
                            .collect();
                        match Nimber64::solve_quadratic(a, b, c) {
                            None => assert_eq!(expected.len(), 256),
                            Some(mut roots) => {
                                roots.sort_unstable();
                                assert_eq!(roots, expected);
                            }
                        }
                    }
                }
            }
            let mut rng = Xorshift::default();
            for (a, r, s) in rng.random_iter((1..=u64::MAX, .., ..)).take(1536) {
                for s in [s, r] {
                    let b = mul(a, r ^ s);
                    let c = mul(mul(a, r), s);
                    let mut roots = Nimber64::solve_quadratic(a, b, c).unwrap();
                    roots.sort_unstable();
                    let mut expected = vec![r.min(s), r.max(s)];
                    expected.dedup();
                    assert_eq!(roots, expected);
                    if b != 0 {
                        // Flipping the trace of ac/b² removes both roots.
                        let d = mul(a, mul(r ^ s, r ^ s));
                        let c = c ^ mul(d, 1 << 63);
                        assert_eq!(Nimber64::solve_quadratic(a, b, c), Some(Vec::new()));
                    }
                }
            }
        }

        #[test]
        fn test_nim_log() {
            for a in 0..16 {
                let mut powers = [None; 16];
                let mut x = 1;
                for i in 0..=15 {
                    powers[x as usize].get_or_insert(i);
                    x = Nimber64::operate(&a, &x);
                }
                for (b, k) in powers.into_iter().enumerate() {
                    assert_eq!(Nimber64::discrete_logarithm(a, b as u64), k);
                }
            }
            let mut rng = Xorshift::default();
            for (a, k) in rng.random_iter((.., ..)).take(64) {
                let b = Nimber64::pow(a, k);
                let j = Nimber64::discrete_logarithm(a, b).unwrap();
                assert!(j <= k);
                assert_eq!(Nimber64::pow(a, j), b);
            }
        }
    }
}

#[codesnip::entry(
    "nimber_log",
    include("Nimber64", "baby_step_giant_step", "linear_congruence")
)]
impl Nimber64 {
    /// Least nonnegative k with a^k = b, taking 0^0 = 1.
    pub fn discrete_logarithm(a: u64, b: u64) -> Option<u64> {
        if b == 1 {
            return Some(0);
        }
        if a == 0 || b == 0 {
            return (a == b).then_some(1);
        }
        // The multiplicative group has square-free order 2^64 - 1.
        let mut residues = Vec::new();
        for p in [3, 5, 17, 257, 641, 65537, 6700417] {
            let x = Self::pow(a, u64::MAX / p);
            let y = Self::pow(b, u64::MAX / p);
            let k = baby_step_giant_step::<Self>(1, x, y, p as usize)?;
            if x != 1 {
                residues.push((1, k as u64, p));
            }
        }
        solve_simultaneous_linear_congruence(residues).map(|(x, _)| x)
    }
}

#[codesnip::entry("tropical")]
pub use self::tropical::{MaxPlus, MinPlus};
#[codesnip::entry("tropical", include("ring", "MaxOperation", "MinOperation"))]
mod tropical {
    use super::*;
    use std::{marker::PhantomData, ops::Add};

    macro_rules! tropical {
        ($name:ident, $op:ident, $doc:literal) => {
            #[doc = $doc]
            /// All finite sums, including zero, must be representable and distinct from infinity.
            pub struct $name<T> {
                _marker: PhantomData<fn() -> T>,
            }

            impl<T> SemiRing for $name<T>
            where
                T: Clone + Ord + Bounded + Zero + Add<Output = T>,
            {
                type T = T;
                type Additive = $op<T>;
                type Multiplicative = Self;
                const MIN_ROW_WIDTH: Option<(usize, usize)> = Some((8, 8));

                #[inline]
                fn add_scaled_assign(x: &mut [T], y: &[T], a: &T) {
                    assert_eq!(x.len(), y.len());
                    let infinity = Self::zero();
                    if *a == infinity {
                        return;
                    }
                    for (x, y) in x.iter_mut().zip(y) {
                        let shift = if *y == infinity { T::zero() } else { a.clone() };
                        Self::add_assign(x, &(shift + y.clone()));
                    }
                }
            }

            impl<T> Magma for $name<T>
            where
                T: Clone + Ord + Bounded + Add<Output = T>,
            {
                type T = T;
                fn operate(x: &T, y: &T) -> T {
                    let infinity = $op::<T>::unit();
                    if *x == infinity || *y == infinity {
                        infinity
                    } else {
                        x.clone() + y.clone()
                    }
                }
            }

            impl<T> Associative for $name<T> where T: Clone + Ord + Bounded + Add<Output = T> {}
            impl<T> Unital for $name<T>
            where
                T: Clone + Ord + Bounded + Zero + Add<Output = T>,
            {
                fn unit() -> T {
                    T::zero()
                }
            }
        };
    }

    tropical!(
        MaxPlus,
        MaxOperation,
        "Max-plus with the minimum value as negative infinity."
    );
    tropical!(
        MinPlus,
        MinOperation,
        "Min-plus with the maximum value as positive infinity."
    );

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn test_tropical_operations() {
            fn check<R>(infinity: i64, best: fn(i64, i64) -> i64)
            where
                R: SemiRing<T = i64>,
            {
                let values = || (-10..=10).chain([infinity]);
                for a in values() {
                    assert!(R::Multiplicative::check_unital(&a));
                    assert_eq!(R::mul(&infinity, &a), infinity);
                    assert_eq!(R::mul(&a, &infinity), infinity);
                    for b in values() {
                        assert_eq!(R::add(&a, &b), best(a, b));
                        if a != infinity && b != infinity {
                            assert_eq!(R::mul(&a, &b), a + b);
                        }
                        for c in values() {
                            assert!(R::Multiplicative::check_associative(&a, &b, &c));
                            assert_eq!(
                                R::mul(&a, &R::add(&b, &c)),
                                R::add(&R::mul(&a, &b), &R::mul(&a, &c))
                            );
                        }
                    }
                }
            }
            check::<MaxPlus<i64>>(i64::MIN, i64::max);
            check::<MinPlus<i64>>(i64::MAX, i64::min);
        }
    }
}
