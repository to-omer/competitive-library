use super::{
    Convolve, ConvolveSteps, MInt, MIntConvert, MemorizedFactorial, One, Zero, modinv,
    montgomery::*, number_theoretic_transform::Montgomery32NttModulus,
};

/// First deg terms of sum_{i+j=k} binom(k,i) a_i b_j, including zero padding.
/// The modulus may be composite but must be below 2^32.
pub fn egf_product<M, C>(a: &[MInt<M>], b: &[MInt<M>], deg: usize) -> Vec<MInt<M>>
where
    M: MIntConvert<usize>,
    C: ConvolveSteps<T = Vec<MInt<M>>>,
{
    let a = &a[..a.len().min(deg)];
    let b = &b[..b.len().min(deg)];
    if a.is_empty() || b.is_empty() {
        return vec![MInt::zero(); deg];
    }
    let n = deg.min(a.len() + b.len() - 1);
    let modulus = M::mod_into() as u64;
    assert!(modulus < 1 << 32);
    if n as u64 <= modulus {
        let table = MemorizedFactorial::new(n - 1);
        // The product is one exactly when (n-1)! is a unit.
        if (table.fact[n - 1] * table.inv_fact[n - 1]).is_one() {
            let scale =
                |f: &[MInt<M>]| f.iter().zip(&table.inv_fact).map(|(&x, y)| x * y).collect();
            let mut result = C::convolve(scale(a), scale(b));
            result.resize(deg, MInt::zero());
            for (x, y) in result.iter_mut().zip(table.fact) {
                *x *= y;
            }
            return result;
        }
    }
    let mut result = vec![MInt::zero(); deg];
    let mut rest = modulus;
    let mut p = 2;
    while rest > 1 {
        // Once all remaining prime factors are at least n, their product
        // can be handled as a single modulus with invertible factorials.
        if p >= n as u64 || p * p > rest {
            p = rest;
        }
        if rest.is_multiple_of(p) {
            let mut q = 1;
            while rest.is_multiple_of(p) {
                q *= p;
                rest /= p;
            }
            let cofactor = modulus / q;
            let weight = MInt::from((cofactor * modinv(cofactor % q, q)) as usize);
            let part = prime_power_product(a, b, n, p, q);
            for (x, value) in result.iter_mut().zip(part) {
                *x += MInt::from(value as usize) * weight;
            }
        }
        p += 1;
    }
    result
}

fn prime_power_product<M>(a: &[MInt<M>], b: &[MInt<M>], n: usize, p: u64, q: u64) -> Vec<u64>
where
    M: MIntConvert<usize>,
{
    let mut units: Vec<_> = (0..n as u64).collect();
    let mut parts = vec![1; n];
    for k in (p as usize..n).step_by(p as usize) {
        units[k] = units[k / p as usize];
        parts[k] = k as u64 / units[k];
    }
    let mut fact = vec![1; n];
    for i in 1..n {
        fact[i] = fact[i - 1] * units[i] % q;
    }
    let mut inv = modinv(fact[n - 1], q);
    for i in (0..n).rev() {
        let next = inv * units[i] % q;
        units[i] = inv;
        inv = next;
    }
    let scale = |data: &[MInt<M>]| -> Vec<_> {
        data.iter()
            .zip(&units)
            .map(|(&x, &u)| usize::from(x) as u64 * u % q)
            .collect()
    };
    let (a, b) = (scale(a), scale(b));
    // The p-part of binom(k,i) is at most p^floor(log_p k): each power
    // contributes at most one carry. Reconstruct the integer sum before reducing.
    let bound = a.len().min(b.len()) as u128 * (q as u128 - 1).pow(2) * n as u128;
    let mut sum = vec![0u128; n];
    let mut modulus = 1;
    macro_rules! lift {
        ($m:ty) => {
            if modulus <= bound {
                lift_product::<$m>(&a, &b, &parts, &mut sum, modulus);
                modulus *= <$m>::MOD as u128;
            }
        };
    }
    lift!(Modulo998244353);
    lift!(Modulo754974721);
    lift!(Modulo469762049);
    lift!(Modulo167772161);
    assert!(modulus > bound);
    for (x, value) in fact.iter_mut().zip(sum) {
        *x = *x * (value % q as u128) as u64 % q;
    }
    fact
}

fn lift_product<N>(a: &[u64], b: &[u64], parts: &[u64], sum: &mut [u128], modulus: u128)
where
    N: Montgomery32NttModulus,
{
    let mut factor = MInt::one();
    let mut powers = Vec::with_capacity(parts.len());
    for &v in parts {
        factor *= MInt::from(v as u32);
        powers.push(factor);
    }
    let scale = |values: &[u64]| {
        let mut inv = powers[values.len() - 1].inv();
        let mut v = Vec::with_capacity(values.len());
        for (&x, &y) in values.iter().zip(parts).rev() {
            v.push(MInt::from(x as u32) * inv);
            inv *= MInt::from(y as u32);
        }
        v.reverse();
        v
    };
    let product = Convolve::<N>::convolve(scale(a), scale(b));
    let inv = MInt::from((modulus % N::MOD as u128) as u32).inv();
    for ((x, y), power) in sum.iter_mut().zip(product).zip(powers) {
        let prev = MInt::from((*x % N::MOD as u128) as u32);
        *x += modulus * ((power * y - prev) * inv).inner() as u128;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        math::{Convolve998244353, MIntConvolve},
        num::mint_basic::{DynMIntU32, DynModuloU32},
        tools::Xorshift,
    };

    #[test]
    fn test_egf_product() {
        fn check<M, C>()
        where
            M: MIntConvert<usize>,
            C: ConvolveSteps<T = Vec<MInt<M>>>,
        {
            let mut rng = Xorshift::default();
            let m = M::mod_into();
            for n in [0, 1, 2, 3, 8, 32, 257] {
                let mut values = |n| {
                    let mut a = vec![MInt::<M>::zero(); n];
                    for (i, x) in a.iter_mut().enumerate() {
                        *x = MInt::from(match i % 7 {
                            0 => m - 1,
                            1 => 0,
                            _ => rng.random(0..m),
                        });
                    }
                    a
                };
                let a = values(n);
                let b = values(n / 2 + 1);
                let len = a.len() + b.len() + 1;
                let mut expected = vec![MInt::zero(); len];
                let mut row = vec![MInt::zero(); len];
                row[0] = MInt::one();
                for (k, value) in expected.iter_mut().enumerate() {
                    for (i, binom) in row[..=k].iter().enumerate() {
                        if i < a.len() && k - i < b.len() {
                            *value += a[i] * b[k - i] * binom;
                        }
                    }
                    for i in (1..=(k + 1).min(len - 1)).rev() {
                        row[i] = row[i] + row[i - 1];
                    }
                }
                for deg in [0, n / 2, n, len] {
                    assert_eq!(egf_product::<M, C>(&a, &b, deg), expected[..deg]);
                    assert_eq!(egf_product::<M, C>(&b, &a, deg), expected[..deg]);
                }
            }
        }
        check::<Modulo998244353, Convolve998244353>();
        for modulus in [1, 12, 512, 4294967291, u32::MAX] {
            DynMIntU32::set_mod(modulus);
            check::<_, MIntConvolve<DynModuloU32>>();
        }
        // At k = 2^15 the lifted sum exceeds the product of the first three primes.
        DynMIntU32::set_mod(1 << 31);
        let a = vec![-DynMIntU32::one(); 32769];
        let mut power = DynMIntU32::one();
        for x in egf_product::<_, MIntConvolve<DynModuloU32>>(&a, &a, a.len()) {
            assert_eq!(x, power);
            power += power;
        }
    }
}
