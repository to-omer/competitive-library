use super::{MInt, MIntBase, MIntConvert, MemorizedFactorial, One, Zero};

pub fn lagrange_interpolation<M>(x: &[MInt<M>], y: &[MInt<M>], t: MInt<M>) -> MInt<M>
where
    M: MIntBase,
{
    let n = x.len();
    debug_assert!(n == y.len());
    if let Some(i) = x.iter().position(|&a| a == t) {
        return y[i];
    }
    let mut prefix = Vec::with_capacity(n);
    let mut product = MInt::one();
    for &a in x {
        prefix.push(product);
        product *= t - a;
    }
    let mut suffix = MInt::one();
    let mut numerator = MInt::zero();
    let mut denominator = MInt::one();
    for i in (0..n).rev() {
        let mut factors = [MInt::one(); 16];
        for points in [&x[..i], &x[i + 1..]] {
            for block in points.chunks(factors.len()) {
                for (p, &b) in factors.iter_mut().zip(block) {
                    *p *= x[i] - b;
                }
            }
        }
        // Add fractions before dividing. Only differences of nodes must be units.
        let d: MInt<M> = factors.into_iter().product();
        numerator = numerator * d + y[i] * prefix[i] * suffix * denominator;
        denominator *= d;
        suffix *= t - x[i];
    }
    numerator / denominator
}

impl<M> MemorizedFactorial<M>
where
    M: MIntConvert<usize>,
{
    /// Lagrange interpolation with (i, f(i)) (0 <= i <= n)
    pub fn lagrange_interpolation<F>(&self, n: usize, f: F, t: MInt<M>) -> MInt<M>
    where
        F: Fn(MInt<M>) -> MInt<M>,
    {
        debug_assert!(0 < n && n < M::mod_into() + 1);
        if usize::from(t) <= n {
            return f(t);
        }
        let mut left = vec![MInt::one(); n + 1];
        for i in 0..n {
            left[i + 1] = left[i] * (t - MInt::from(i));
        }
        let (mut res, mut right) = (MInt::zero(), MInt::one());
        for i in (0..=n).rev() {
            res += f(MInt::from(i)) * left[i] * right * self.inv_fact[i] * self.inv_fact[n - i];
            right *= MInt::from(i) - t;
        }
        res
    }
}

pub fn lagrange_interpolation_polynomial<M>(x: &[MInt<M>], y: &[MInt<M>]) -> Vec<MInt<M>>
where
    M: MIntBase,
{
    let n = x.len() - 1;
    let mut dp = vec![MInt::zero(); n + 2];
    let mut ndp = vec![MInt::zero(); n + 2];
    dp[0] = -x[0];
    dp[1] = MInt::one();
    for x in x.iter().skip(1) {
        for j in 0..=n + 1 {
            ndp[j] = -dp[j] * x + if j >= 1 { dp[j - 1] } else { MInt::zero() };
        }
        std::mem::swap(&mut dp, &mut ndp);
    }
    let mut res = vec![MInt::zero(); n + 1];
    for i in 0..=n {
        let t = y[i]
            / (0..=n)
                .map(|j| if i != j { x[i] - x[j] } else { MInt::one() })
                .product::<MInt<M>>();
        if t.is_zero() {
            continue;
        } else if x[i].is_zero() {
            for j in 0..=n {
                res[j] += dp[j + 1] * t;
            }
        } else {
            let xinv = x[i].inv();
            let mut pre = MInt::zero();
            for j in 0..=n {
                let d = -(dp[j] - pre) * xinv;
                res[j] += d * t;
                pre = d;
            }
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        num::mint_basic::DynMIntU32 as M,
        tools::{Xorshift, testutil::sample_usize},
    };

    #[test]
    fn test_lagrange_interpolation() {
        // Differences of i^2 are units, but t - i^2 need not be.
        M::set_mod(521 * 523);
        let mut rng = Xorshift::default();
        for n in sample_usize(&mut rng, 20, 0..=256, 96) {
            let coefficients: Vec<M> = rng.random_iter(..).take(n).collect();
            let eval = |t: M| coefficients.iter().rev().fold(M::zero(), |v, a| v * t + a);
            let x: Vec<M> = (0..n).map(|i| M::from(i * i)).collect();
            let y: Vec<_> = x.iter().copied().map(eval).collect();
            for t in [M::zero(), M::from(n * n), rng.random(..)] {
                assert_eq!(lagrange_interpolation(&x, &y, t), eval(t));
            }
        }
    }
}
