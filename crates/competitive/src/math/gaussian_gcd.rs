use super::Complex;

impl Complex<i64> {
    /// A Gaussian gcd up to units. Component magnitudes must fit in u32.
    pub fn gaussian_gcd(mut self, mut other: Self) -> Self {
        while other.re != 0 || other.im != 0 {
            let a = self.map(|v| v as f64);
            let b = other.map(|v| v as f64);
            let inv = 1.0 / b.norm();
            let q = (a * b.conjugate() * inv).map(|v| v.round_ties_even() as i64);
            (self, other) = (other, self - other * q);
        }
        self
    }

    /// Gaussian gcds of pairs whose component magnitudes fit in u32.
    pub fn gaussian_gcd_batch(pairs: impl IntoIterator<Item = (Self, Self)>) -> Vec<Self> {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            if is_x86_feature_detected!("avx512f") {
                // SAFETY: AVX2, FMA and AVX-512F are available.
                return unsafe { Self::gaussian_gcd_avx512(pairs) };
            }
            // SAFETY: Both AVX2 and FMA are available.
            return unsafe { Self::gaussian_gcd_avx2(pairs) };
        }
        pairs.into_iter().map(|(a, b)| a.gaussian_gcd(b)).collect()
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    fn gaussian_gcd_avx2(pairs: impl IntoIterator<Item = (Self, Self)>) -> Vec<Self> {
        Self::gaussian_gcd_blocks(pairs)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma,avx512f")]
    fn gaussian_gcd_avx512(pairs: impl IntoIterator<Item = (Self, Self)>) -> Vec<Self> {
        Self::gaussian_gcd_blocks(pairs)
    }

    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    fn gaussian_gcd_blocks(pairs: impl IntoIterator<Item = (Self, Self)>) -> Vec<Self> {
        let mut pairs = pairs.into_iter();
        let mut result = Vec::with_capacity(pairs.size_hint().0);
        const N: usize = 32;
        loop {
            let mut a = [0.0; N];
            let mut b = [0.0; N];
            let mut c = [0.0; N];
            let mut d = [0.0; N];
            let mut count = 0;
            for (x, y) in pairs.by_ref().take(N) {
                a[count] = x.re as f64;
                b[count] = x.im as f64;
                c[count] = y.re as f64;
                d[count] = y.im as f64;
                count += 1;
            }
            if count == 0 {
                return result;
            }
            loop {
                let mut active = false;
                for i in 0..N {
                    let norm = c[i].mul_add(c[i], d[i] * d[i]);
                    let inv = 1.0 / norm;
                    let re = (a[i].mul_add(c[i], b[i] * d[i]) * inv).round_ties_even();
                    let im = (b[i].mul_add(c[i], -a[i] * d[i]) * inv).round_ties_even();
                    let x = im.mul_add(d[i], (-re).mul_add(c[i], a[i]));
                    let y = (-im).mul_add(c[i], (-re).mul_add(d[i], b[i]));
                    a[i] = if norm == 0.0 { a[i] } else { c[i] };
                    b[i] = if norm == 0.0 { b[i] } else { d[i] };
                    c[i] = if norm == 0.0 { 0.0 } else { x };
                    d[i] = if norm == 0.0 { 0.0 } else { y };
                    active |= c[i] != 0.0 || d[i] != 0.0;
                }
                if !active {
                    break;
                }
            }
            result.extend((0..count).map(|i| Self::new(a[i] as i64, b[i] as i64)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_gaussian_gcd() {
        let mut rng = Xorshift::default();
        let max = u32::MAX as i64;
        let mut pairs = Vec::new();
        for a in [-max, -3, -2, -1, 0, 1, 2, 3, max] {
            for b in [-max, -3, -2, -1, 0, 1, 2, 3, max] {
                for c in [-max, -3, -2, -1, 0, 1, 2, 3, max] {
                    for d in [-max, -3, -2, -1, 0, 1, 2, 3, max] {
                        pairs.push((Complex::new(a, b), Complex::new(c, d)));
                    }
                }
            }
        }
        for (a, b, c, d) in rng
            .random_iter((-max..=max, -max..=max, -max..=max, -max..=max))
            .take(200_000)
        {
            pairs.push((Complex::new(a, b), Complex::new(c, d)));
        }
        for n in [0, 1, 15, 16, 17, 31, 32, 33] {
            assert_eq!(
                Complex::gaussian_gcd_batch(pairs[..n].iter().copied()).len(),
                n
            );
        }
        let gcds = Complex::gaussian_gcd_batch(pairs.iter().copied());
        assert_eq!(gcds.len(), pairs.len());
        for ((a, b), g) in pairs.into_iter().zip(gcds) {
            let (mut x, mut y) = (a.map(i128::from), b.map(i128::from));
            while y.norm() != 0 {
                let m = y.norm();
                let q = (x * y.conjugate()).map(|z| (z + m / 2).div_euclid(m));
                (x, y) = (y, x - q * y);
            }
            for z in [g, a.gaussian_gcd(b)] {
                let z = z.map(i128::from);
                assert_eq!(z.norm(), x.norm());
                assert_eq!(
                    (x * z.conjugate()).re.abs() + (x * z.conjugate()).im.abs(),
                    x.norm()
                );
            }
        }
    }
}
