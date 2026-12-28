use super::{MInt, MIntConvert, One, Zero};

// At 4 bytes per element, lanes of length 1024 would share an L1 cache set.
const MAX_LANE: usize = 1008;

/// Sum of r^i i^d for 0 <= i < n, with 0^0 = 1. The modulus must be prime and exceed d + 1.
pub fn sum_of_exponential_times_polynomial<M>(r: MInt<M>, d: usize, n: usize) -> MInt<M>
where
    M: MIntConvert<usize>,
{
    if n == 0 {
        return MInt::zero();
    }
    if d == 0 {
        return if r.is_one() {
            MInt::from(n)
        } else {
            (MInt::one() - r.pow(n)) / (MInt::one() - r)
        };
    }
    if r.is_zero() {
        return MInt::zero();
    }
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 is available on this CPU.
        return unsafe { finite_avx2(r, d, n) };
    }
    finite(r, d, n)
}

/// Evaluates the rational generating function sum_{i>=0} r^i i^d at r != 1.
/// The modulus must be prime and exceed d + 1.
pub fn sum_of_exponential_times_polynomial_limit<M>(r: MInt<M>, d: usize) -> MInt<M>
where
    M: MIntConvert<usize>,
{
    if d == 0 {
        return (MInt::one() - r).inv();
    }
    if r.is_zero() {
        return MInt::zero();
    }
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 is available on this CPU.
        return unsafe { limit_avx2(r, d) };
    }
    limit(&powers(d.div_ceil(2), d), r, d)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn finite_avx2<M>(r: MInt<M>, d: usize, n: usize) -> MInt<M>
where
    M: MIntConvert<usize>,
{
    finite(r, d, n)
}

#[inline(always)]
fn finite<M>(r: MInt<M>, d: usize, n: usize) -> MInt<M>
where
    M: MIntConvert<usize>,
{
    let degree = d + usize::from(r.is_one());
    let mid = degree.div_ceil(2);
    let mut values = powers(mid.min(n - 1), d);
    if n <= mid + 1 {
        return values
            .into_iter()
            .rev()
            .fold(MInt::zero(), |s, x| r * s + x);
    }
    // h(i) - r h(i+1) = i^d. Sampling around zero needs just half the powers.
    let initial = if r.is_one() {
        MInt::zero()
    } else {
        limit(&values, r, d)
    };
    let inv = r.inv();
    let mut left = initial;
    let mut right = initial;
    values.resize(degree + 1, MInt::zero());
    let (negative, positive) = values.split_at_mut(mid + 1);
    for i in 0..mid {
        if i < positive.len() {
            right = (right - negative[i]) * inv;
            positive[i] = right;
        }
        let v = negative[i + 1];
        negative[i] = left;
        left = left * r + if d.is_multiple_of(2) { v } else { -v };
    }
    negative[mid] = left;
    negative.reverse();
    let t = MInt::from(n) + MInt::from(mid);
    initial - r.pow(n) * evaluate(&values, t)
}

// Evaluate the Lagrange sum without storing factorials. Each interval maps
// (sum, weight) to (a * sum + b * weight, c * weight) with a common denominator.
#[inline(always)]
fn evaluate<M>(values: &[MInt<M>], t: MInt<M>) -> MInt<M>
where
    M: MIntConvert<usize>,
{
    const W: usize = 16;
    let d = values.len() - 1;
    let mut sum = MInt::zero();
    let mut weight = MInt::one();
    let mut factorial = MInt::one();
    let mut start = 0;
    while d - start >= W {
        let len = ((d - start) / W).min(MAX_LANE);
        let mut a = [MInt::one(); W];
        let mut b = [MInt::zero(); W];
        let mut c = a;
        let mut f = a;
        let mut index: [_; W] = std::array::from_fn(|i| MInt::from(start + i * len));
        for j in 0..len {
            let v: [_; W] = std::array::from_fn(|i| values[start + i * len + j]);
            for i in 0..W {
                let x = t - index[i];
                let k = index[i] + MInt::one();
                b[i] = (b[i] * x + c[i] * v[i]) * k;
                c[i] *= x * (index[i] - MInt::from(d));
                a[i] *= x * k;
                f[i] *= k;
                index[i] = k;
            }
        }
        for i in 0..W {
            sum = a[i] * sum + b[i] * weight;
            weight *= c[i];
            factorial *= f[i];
        }
        start += W * len;
    }
    for (j, &v) in values.iter().enumerate().take(d).skip(start) {
        let x = t - MInt::from(j);
        let k = MInt::from(j + 1);
        sum = (sum * x + weight * v) * k;
        weight *= x * (MInt::from(j) - MInt::from(d));
        factorial *= k;
    }
    sum = sum * (t - MInt::from(d)) + weight * values[d];
    let result = sum / (factorial * factorial);
    if d.is_multiple_of(2) { result } else { -result }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn limit_avx2<M>(r: MInt<M>, d: usize) -> MInt<M>
where
    M: MIntConvert<usize>,
{
    limit(&powers(d.div_ceil(2), d), r, d)
}

#[inline(always)]
fn limit<M>(values: &[MInt<M>], r: MInt<M>, d: usize) -> MInt<M>
where
    M: MIntConvert<usize>,
{
    // The numerator of sum i^d r^i has coefficients p[k] = p[d+1-k].
    // Sum the lower half against both r^k and r^(d+1-k), counting the center once.
    const W: usize = 16;
    let n = d + 1;
    let m = n / 2;
    let inv = r.inv();
    let mut x = MInt::zero();
    let mut y = MInt::zero();
    let mut c = MInt::one();
    let mut sum = MInt::zero();
    let mut start = 0;
    while m - start >= W {
        let len = ((m - start) / W).min(MAX_LANE);
        let mut a = [MInt::zero(); W];
        let mut b = a;
        let mut z = a;
        let mut numerator = [MInt::one(); W];
        let mut denominator = numerator;
        let mut up: [_; W] =
            std::array::from_fn(|i| MInt::from(start + (i + 1) * len - 1) - MInt::from(n));
        let mut down = up.map(|u| u + MInt::from(n + 1));
        let mut left = [MInt::zero(); W];
        let mut right = left;
        let mut up_inv = up.map(|u| u * inv);
        let mut up_r = up.map(|u| u * r);
        // Scanning a lane backwards accumulates its two geometric sums and
        // the three contributions of the incoming signed binomial coefficient
        // (z, left, right) over the same denominator.
        for j in (0..len).rev() {
            let row: [_; W] = std::array::from_fn(|i| values[m - start - i * len - j]);
            for (i, v) in row.into_iter().enumerate() {
                a[i] = a[i] * r + v;
                b[i] = if d.is_multiple_of(2) {
                    inv * (b[i] + v)
                } else {
                    inv * b[i] + v
                };
                let weight = a[i] + b[i] - if d.is_multiple_of(2) { MInt::zero() } else { v };
                numerator[i] *= up[i];
                denominator[i] *= down[i];
                z[i] = up[i] * z[i] + denominator[i] * weight;
                // Factor out the current powers of r and 1/r from the two sums.
                left[i] = left[i] * up_inv[i] + denominator[i];
                right[i] = right[i] * up_r[i] + denominator[i];
                up_inv[i] -= inv;
                up_r[i] -= r;
                up[i] -= MInt::one();
                down[i] -= MInt::one();
            }
        }
        let step = r.pow(len);
        let back = inv.pow(len);
        for i in 0..W {
            let scale = c / denominator[i];
            sum += x * r * a[i] + y * b[i] + scale * z[i];
            x = x * step + left[i] * scale * (step * inv);
            y = y * back + right[i] * scale * back;
            c = numerator[i] * scale;
        }
        start += W * len;
    }
    for j in start..m {
        x = r * x + c;
        let next = inv * (y + c);
        sum += values[m - j] * (x + if d.is_multiple_of(2) { next } else { y });
        y = next;
        c *= (MInt::from(j) - MInt::from(n)) / MInt::from(j + 1);
    }
    sum * r.pow(n - m) / (MInt::one() - r).pow(n)
}

#[inline(always)]
fn powers<M>(n: usize, d: usize) -> Vec<MInt<M>>
where
    M: MIntConvert<usize>,
{
    let mut values = vec![MInt::zero(); n + 1];
    for (i, x) in values.iter_mut().enumerate().take(6).skip(1) {
        *x = MInt::from(i).pow(d);
    }
    let limit = n.isqrt();
    let mut primes = Vec::new();
    let mut indices = Vec::new();
    let mut start = 6;
    while start <= n {
        let end = (2 * start).min(start + 32766).min(n + 1);
        let (known, rest) = values.split_at_mut(start);
        let segment = &mut rest[..end - start];
        // All cofactors are in the already computed prefix.
        for (pair, x) in segment.chunks_mut(2).zip(&known[start / 2..]) {
            pair[0] = *x * known[2];
        }
        for (y, x) in segment
            .iter_mut()
            .skip(3)
            .step_by(6)
            .zip(known[start / 3 + 1..].iter().step_by(2))
        {
            *y = *x * known[3];
        }
        for &p in &primes {
            if p * p >= end {
                break;
            }
            let lo = start.div_ceil(p).max(p);
            for residue in [1, 5] {
                let j = lo + (residue + 6 - lo % 6) % 6;
                if j * p < end {
                    for (y, x) in segment[j * p - start..]
                        .iter_mut()
                        .step_by(6 * p)
                        .zip(known[j..].iter().step_by(6))
                    {
                        *y = *x * known[p];
                    }
                }
            }
        }
        // Primes in the first segments may also be factors of later segments.
        indices.resize(segment.len() / 3, 0);
        let mut count = 0;
        for (i, row) in segment.as_chunks::<6>().0.iter().enumerate() {
            for j in [1, 5] {
                indices[count] = start + i * 6 + j;
                count += usize::from(row[j].is_zero());
            }
        }
        indices.truncate(count);
        for (i, x) in segment.iter().enumerate().skip(segment.len() / 6 * 6) {
            if x.is_zero() {
                indices.push(start + i);
            }
        }
        if start == 6 && limit >= 5 {
            primes.push(5);
        }
        if start <= limit {
            primes.extend(indices.iter().copied().take_while(|&i| i <= limit));
        }
        let (chunks, tail) = indices.as_chunks::<64>();
        for chunk in chunks {
            let mut bases = chunk.map(MInt::from);
            let mut result = [MInt::one(); 64];
            let mut exp = d;
            while exp != 0 {
                if exp & 1 != 0 {
                    for (x, b) in result.iter_mut().zip(bases) {
                        *x *= b;
                    }
                }
                for b in &mut bases {
                    *b *= *b;
                }
                exp >>= 1;
            }
            for (&i, x) in chunk.iter().zip(result) {
                values[i] = x;
            }
        }
        for &i in tail {
            values[i] = MInt::from(i).pow(d);
        }
        start = end;
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        num::{mint_basic::DynModuloU32, montgomery::Modulo998244353},
        tools::{Xorshift, testutil::sample_usize},
    };

    #[test]
    fn test_sum_of_exponential_times_polynomial() {
        fn check<M>(max_d: usize)
        where
            M: MIntConvert<usize>,
        {
            let mut rng = Xorshift::default();
            for d in sample_usize(&mut rng, 33, 0..=max_d, 64) {
                for r in
                    [0, 1, M::mod_into() - 1, rng.random(2..M::mod_into())].map(MInt::<M>::from)
                {
                    let mut sum = MInt::zero();
                    let mut power = MInt::one();
                    let mut start = 0;
                    for n in [0, 1, d / 2 + 1, d / 2 + 2, d + 3, 3 * d + 11] {
                        for i in start..n {
                            sum += power * MInt::from(i).pow(d);
                            power *= r;
                        }
                        assert_eq!(sum_of_exponential_times_polynomial(r, d, n), sum);
                        start = n;
                    }
                }
            }
        }
        check::<Modulo998244353>(1025);
        for p in [3, 97, 4_294_967_291] {
            MInt::<DynModuloU32>::set_mod(p);
            check::<DynModuloU32>(257.min(p as usize - 2));
        }
        for d in [32_255, 32_256, 32_257, 65_535] {
            let r = MInt::<Modulo998244353>::from(17);
            let expected = (0..2 * d)
                .rev()
                .fold(MInt::zero(), |sum, i| sum * r + MInt::from(i).pow(d));
            assert_eq!(sum_of_exponential_times_polynomial(r, d, 2 * d), expected);
        }
    }

    #[test]
    fn test_sum_of_exponential_times_polynomial_limit() {
        fn check<M>(max_d: usize)
        where
            M: MIntConvert<usize>,
        {
            let mut rng = Xorshift::default();
            let mut factorial_stirling = vec![MInt::<M>::zero(); max_d + 1];
            factorial_stirling[0] = MInt::one();
            for d in 0..=max_d {
                for k in (1..=d).rev() {
                    factorial_stirling[k] =
                        MInt::from(k) * (factorial_stirling[k - 1] + factorial_stirling[k]);
                }
                if d > 0 {
                    factorial_stirling[0] = MInt::zero();
                }
                for r in [0, M::mod_into() - 1, rng.random(2..M::mod_into())].map(MInt::<M>::from) {
                    let inv = (MInt::one() - r).inv();
                    let expected = factorial_stirling[..=d]
                        .iter()
                        .rev()
                        .fold(MInt::zero(), |x, &a| x * r * inv + a)
                        * inv;
                    assert_eq!(sum_of_exponential_times_polynomial_limit(r, d), expected);
                }
            }
        }
        check::<Modulo998244353>(1025);
        for p in [3, 97, 4_294_967_291] {
            MInt::<DynModuloU32>::set_mod(p);
            check::<DynModuloU32>(257.min(p as usize - 2));
        }
        // One full period of i^d gives (1 - r^p) times the generating function.
        let p = 65_537;
        MInt::<DynModuloU32>::set_mod(p as u32);
        let r = MInt::<DynModuloU32>::from(17);
        for d in [32_255, 32_256, 32_257, p - 2] {
            let period = (0..p)
                .rev()
                .fold(MInt::zero(), |sum, i| sum * r + MInt::from(i).pow(d));
            assert_eq!(
                sum_of_exponential_times_polynomial_limit(r, d) * (MInt::one() - r),
                period
            );
        }
    }

    #[test]
    fn test_powers() {
        for d in [1, 2, 31, 32767, 65536, 1_000_000] {
            let v = powers::<Modulo998244353>(131_073, d);
            for (i, x) in v.into_iter().enumerate() {
                assert_eq!(x, MInt::from(i).pow(d));
            }
        }
    }
}
