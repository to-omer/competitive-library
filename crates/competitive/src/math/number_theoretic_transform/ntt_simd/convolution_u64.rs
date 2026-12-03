use super::*;

#[target_feature(enable = "avx2")]
pub fn convolve(a: &[u64], b: &[u64]) -> Vec<u64> {
    let len = a.len() + b.len() - 1;
    let size = len.next_power_of_two();
    let mut residues = [
        convolve_u64_residues::<0>(a, b, size),
        convolve_u64_residues::<1>(a, b, size),
        convolve_u64_residues::<2>(a, b, size),
        convolve_u64_residues::<3>(a, b, size),
        convolve_u64_residues::<4>(a, b, size),
    ];
    let factors = const {
        [
            cofactor(0) as u64,
            cofactor(1) as u64,
            cofactor(2) as u64,
            cofactor(3) as u64,
            cofactor(4) as u64,
        ]
    };
    let product = factors[0].wrapping_mul(U64_PRIMES[0] as u64);
    let padded_len = len.next_multiple_of(8);
    for row in &mut residues {
        row.resize(padded_len, 0);
    }
    let mut result = Vec::with_capacity(padded_len);
    let chunks = residues.each_ref().map(|r| r.as_chunks::<8>().0);
    for i in 0..padded_len / 8 {
        let group = chunks.map(|row| &row[i]);
        let values: [u64; 8] = std::array::from_fn(|lane| {
            let values = group.map(|v| v[lane] as u64);
            // Each coefficient is below 2^148, or 0.302 times the prime product.
            // Replacing each reciprocal by 2^-30 shifts the CRT quotient by less than 0.184.
            let q = (values.iter().sum::<u64>() + (1 << 29)) >> 30;
            values
                .into_iter()
                .zip(factors)
                .fold(0u64, |v, (x, f)| v.wrapping_add(x.wrapping_mul(f)))
                .wrapping_sub(q.wrapping_mul(product))
        });
        result.extend(values);
    }
    result.truncate(len);
    result
}

const U64_PRIMES: [u32; 5] = [1053818881, 1051721729, 1045430273, 1012924417, 1007681537];

struct U64Prime<const I: usize>;
impl<const I: usize> MontgomeryReduction32 for U64Prime<I> {
    const MOD: u32 = U64_PRIMES[I];
}
impl<const I: usize> Montgomery32NttModulus for U64Prime<I> {}

const fn cofactor(index: usize) -> u128 {
    let mut product = 1;
    let mut j = 0;
    while j < U64_PRIMES.len() {
        if j != index {
            product *= U64_PRIMES[j] as u128;
        }
        j += 1;
    }
    product
}

#[target_feature(enable = "avx2")]
fn convolve_u64_residues<const I: usize>(a: &[u64], b: &[u64], size: usize) -> Vec<u32> {
    // With R = 2^32, encode x as x / R to save a multiplication per input.
    // The leaf product then holds xy / R^3. The inverse supplies R^3 / cofactor.
    let scale = const {
        let p = U64Prime::<I>::MOD;
        let r = U64Prime::<I>::R;
        let n2 = U64Prime::<I>::N2;
        let c = (cofactor(I) % p as u128) as u32;
        let inv = mod_pow(mod_mul(c, n2, p, r), p - 2, p, r, U64Prime::<I>::N1);
        mod_mul(inv, (n2 as u64 * n2 as u64 % p as u64) as u32, p, r)
    };
    let encode = |input: &[u64]| {
        let mut out = Vec::with_capacity(size);
        advise_huge_pages(&mut out);
        out.extend(input.iter().map(|&x| {
            let p = U64Prime::<I>::MOD;
            let lo = x as u32;
            let hi = (x >> 32) as u32;
            // Subtract a multiple of p with the same low word as x before division by 2^32.
            let q = lo.wrapping_mul(U64Prime::<I>::R.wrapping_neg());
            let sub = ((q as u64 * p as u64) >> 32) as u32;
            // All five primes satisfy 4p < 2^32 < 5p.
            let hi = hi.min(hi.wrapping_sub(4 * p));
            let hi = hi.min(hi.wrapping_sub(2 * p));
            let hi = hi.min(hi.wrapping_sub(p));
            let diff = hi.wrapping_sub(sub);
            MInt::<U64Prime<I>>::new_unchecked(diff.min(diff.wrapping_add(p)))
        }));
        // SAFETY: the AVX2 caller chooses a supported power-of-two size for these primes.
        unsafe { transform_blocks_avx2(&mut out, size) };
        out
    };
    let mut f = encode(a);
    // SAFETY: both transformed operands have the same supported block size.
    unsafe {
        multiply_blocks_avx2(&mut f, Some(&encode(b)));
        inverse_transform_blocks_avx2(&mut f, scale);
    }
    f.truncate(a.len() + b.len() - 1);
    f.into_iter().map(MInt::into_raw).collect()
}
