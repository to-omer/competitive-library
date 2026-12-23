/// Floor of the k-th root for k > 0.
pub fn kth_root(n: u64, k: u32) -> u64 {
    assert!(k > 0);
    if k == 1 || n < 2 {
        return n;
    }
    if k == 2 {
        let x = (n as f64).sqrt() as u64;
        return x - u64::from(x as u128 * x as u128 > n as u128);
    }
    if k == 3 {
        static CUBE: [f64; 512] = {
            let mut table = [0.0; 512];
            let mut i = 64;
            while i < 512 {
                let a = (i as f64 + 0.5) * (1u64 << 55) as f64;
                let mut x = 1_600_000.0;
                let mut j = 0;
                while j < 8 {
                    x = (2.0 * x + a / (x * x)) / 3.0;
                    j += 1;
                }
                table[i] = x;
                i += 1;
            }
            table
        };
        let shift = n.leading_zeros() / 3;
        let a = n << (3 * shift);
        let r = CUBE[(a >> 55) as usize];
        let b = r * r * r;
        let a = a as f64;
        let x = (r * (b + 2.0 * a) / (2.0 * b + a)) as u64 >> shift;
        let too_large = x as u128 * (x * x) as u128 > n as u128;
        let too_small = (x + 1) as u128 * ((x + 1) * (x + 1)) as u128 <= n as u128;
        return x - too_large as u64 + too_small as u64;
    }
    if k >= 12 {
        static POWERS: [[u64; 41]; 53] = {
            let mut table = [[0; 41]; 53];
            let mut i = 0;
            while i < 53 {
                let mut j = 2;
                while j < 41 {
                    table[i][j] = (j as u64).saturating_pow(i as u32 + 12);
                    j += 1;
                }
                i += 1;
            }
            table
        };
        let row = &POWERS[k.min(64) as usize - 12];
        return (row.partition_point(|&v| v <= n.min(u64::MAX - 1)) - 1) as u64;
    }
    fn root<const K: u32>(n: u64) -> u64 {
        let a = n as f64;
        let bias = 1.0f64.to_bits();
        // The bit approximation overestimates the mantissa. Center its error
        // before one Halley step, then settle both boundaries with integer powers.
        let r = 0.965 * f64::from_bits(bias + (a.to_bits() - bias) / K as u64);
        let b = r.powi(K as i32);
        let t = K as f64 * (b + a);
        let r = r * ((t + (a - b)) / (t - (a - b)));
        let mut x = r as u64;
        while x.checked_pow(K).is_none_or(|v| v > n) {
            x -= 1;
        }
        while (x + 1).checked_pow(K).is_some_and(|v| v <= n) {
            x += 1;
        }
        x
    }
    match k {
        4 => {
            let x = (n as f64).sqrt().sqrt() as u64;
            x - u64::from(x.pow(2) as u128 * x.pow(2) as u128 > n as u128)
        }
        5 => root::<5>(n),
        6 => root::<6>(n),
        7 => root::<7>(n),
        8 => root::<8>(n),
        9 => root::<9>(n),
        10 => root::<10>(n),
        11 => root::<11>(n),
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::integer_cases};

    #[test]
    fn test_kth_root() {
        let mut rng = Xorshift::default();
        for k in (1..=65).chain([u32::MAX]) {
            let check = |n: u64| {
                let x = kth_root(n, k);
                assert!(x.checked_pow(k).is_some_and(|v| v <= n), "{n} {k} {x}");
                assert!(
                    x.checked_add(1)
                        .and_then(|r| r.checked_pow(k))
                        .is_none_or(|v| v > n),
                    "{n} {k} {x}"
                );
            };
            for n in integer_cases(0..=u64::MAX).chain(rng.random_iter(..).take(20_000)) {
                check(n);
            }
            for x in (0u64..)
                .take_while(|&x| {
                    x <= if k == 3 { 2_642_245 } else { 100_000 } && x.checked_pow(k).is_some()
                })
                .chain(
                    [u32::MAX as u64]
                        .into_iter()
                        .filter(|x| x.checked_pow(k).is_some()),
                )
            {
                let n = x.pow(k);
                check(n.saturating_sub(1));
                check(n);
                check(n.saturating_add(1));
            }
        }
    }
}
