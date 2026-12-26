use super::{
    AddMulOperation, AdditiveOperation, ArrayOperation, DirichletPrefixSums, MInt, MIntConvert,
    MIntDotProduct,
};

impl<M> DirichletPrefixSums<MInt<M>>
where
    M: MIntDotProduct + MIntConvert<u64>,
{
    /// Sums a multiplicative function through positive `n` whose value at a prime is
    /// `constant + linear * p`. The callback supplies the values at `p^e` for `e >= 2`.
    pub fn multiplicative_sum_linear(
        n: u64,
        constant: MInt<M>,
        linear: MInt<M>,
        prime_power: impl FnMut(u64, u32) -> MInt<M>,
    ) -> MInt<M> {
        #[cfg(target_arch = "x86_64")]
        if (2049..=1 << 44).contains(&n)
            && <M as MIntConvert<u64>>::mod_into() < 1 << 30
            && is_x86_feature_detected!("avx2")
            // The generic sieve uses its small-input loop while floor(sqrt(n)) <= 128.
            && (n >= 129 * 129 || !is_x86_feature_detected!("avx512f"))
        {
            // SAFETY: AVX2 was detected.
            return unsafe { segmented::sum(n, constant, linear, prime_power) };
        }
        DirichletPrefixSums::from_fn(n, |x| {
            // Halve the even factor before reduction, including for even moduli.
            let sum = MInt::from(x.div_ceil(2)) * MInt::from(x | 1);
            [MInt::from(x), sum]
        })
        .prime_prefix_sums::<ArrayOperation<AdditiveOperation<_>, 2>>(|[_, p], [count, sum]| {
            [*count, *p * *sum]
        })
        .map(|[count, sum]| constant * *count + linear * *sum)
        .multiplicative_sum::<AddMulOperation<_>>(prime_power)
    }
}

#[cfg(target_arch = "x86_64")]
mod segmented {
    use super::super::{PrimeList, advise_huge_pages};
    use super::{MInt, MIntConvert};
    use std::arch::x86_64::*;
    use std::mem::transmute;

    #[target_feature(enable = "avx2")]
    pub fn sum<M>(
        n: u64,
        constant: MInt<M>,
        linear: MInt<M>,
        mut prime_power: impl FnMut(u64, u32) -> MInt<M>,
    ) -> MInt<M>
    where
        M: MIntConvert<u64>,
    {
        let modulus = <M as MIntConvert<u64>>::mod_into();
        let (a, b) = (u64::from(constant), u64::from(linear));
        let mut power = |p: u64, e: u32| {
            if e == 1 {
                (a + b * p) % modulus
            } else {
                u64::from(prime_power(p, e))
            }
        };
        // Keep v = n/i for i <= d. Below this, a segmented sieve suffices.
        // d^5 <= n^2 guarantees that i has at most one prime divisor above cbrt(v).
        let mut d = (((n as f64).cbrt() * 5.75) as u64)
            .min((n as f64).powf(0.4) as u64)
            .max(1);
        while u128::from(d).pow(5) > u128::from(n).pow(2) {
            d -= 1;
        }
        let y = n / (d + 1);
        let size = d as usize + 1;
        let primes = PrimeList::new(y.max(n.isqrt()) as u32);
        let ps: Vec<u64> = primes.primes_lte(n.isqrt() as u32).map(u64::from).collect();
        // One-based index of the largest prime factor, zero for 1.
        let mut largest = vec![0usize; size];
        for (k, &p) in ps.iter().enumerate().take_while(|&(_, &p)| p <= d) {
            for i in (p as usize..size).step_by(p as usize) {
                largest[i] = k + 1;
            }
        }
        let len = ps.partition_point(|&p| p * p <= y);
        let Rows {
            mut fsum,
            sparse,
            offsets,
        } = sieve(n, d, &primes, &ps[..len], &largest, modulus, &mut power);

        // With p^2 <= v < p^3 only prime cofactors remain. The low half
        // stores pi(x) and the high half the prime sum modulo the coefficient modulus.
        let mut table = Vec::with_capacity((y / 2 + 1) as usize);
        advise_huge_pages(&mut table);
        let (mut cnt, mut sum) = (1u64, 2 % modulus);
        for p in primes.primes_lte(y as u32).map(u64::from).skip(1) {
            let k = p as usize / 2;
            table.resize(k, cnt | (sum << 32));
            cnt += 1;
            sum = (sum + p) % modulus;
        }
        table.resize((y / 2 + 1) as usize, cnt | (sum << 32));
        let mut prefix = Vec::with_capacity(ps.len() + 1);
        prefix.push([0u64; 4]);
        for (k, &p) in ps.iter().enumerate() {
            let [s, pair, fun, w] = prefix[k];
            let z = power(p, 1);
            let fw = (w + z) % modulus;
            prefix.push([
                (s + p) % modulus,
                (pair + p * s) % modulus,
                (fun + z * fw + modulus - power(p, 2)) % modulus,
                fw,
            ]);
        }
        let vs: Vec<_> = (0..=d).map(|i| n / i.max(1)).collect();
        let recip: Vec<_> = ps.iter().map(|&p| (1.0 / p as f64).next_up()).collect();
        let mut sub = vec![[0u64; 2]; size];
        let mut before = sub.clone();
        let mut cnt: Vec<_> = vs.iter().map(|&v| v - 1).collect();
        let mut sum: Vec<_> = vs
            .iter()
            .map(|&v| ((v as u128 * (v as u128 + 1) / 2 - 1) % modulus as u128) as u64)
            .collect();

        for (k, &p) in ps.iter().enumerate().skip(len) {
            if p * p > n / p {
                break;
            }
            let mut q = p * p;
            let mut e = 2;
            while q <= n / p {
                let w = power(p, e);
                let next = power(p, e + 1);
                for i in d / q + 1..=d.min(n / q / p) {
                    if largest[i as usize] <= k {
                        let x = n / q / i;
                        let cell = table[((x - 1) / 2) as usize];
                        let c = cell as u32 as u64;
                        let s = cell >> 32;
                        fsum[i as usize] = (fsum[i as usize]
                            + w * ((a * c + b * s) % modulus + modulus - prefix[k + 1][3])
                            + next)
                            % modulus;
                    }
                }
                q *= p;
                e += 1;
            }
        }

        let ab = a * b % modulus;
        let aa = a * a % modulus;
        let bb = b * b % modulus;
        let (mut lo, mut hi) = (ps.len(), ps.len());
        for (i, &v) in vs.iter().enumerate().skip(1) {
            let bound = d / i as u64;
            while lo > 0 {
                let p = ps[lo - 1];
                if p <= bound || p * p <= v / p {
                    break;
                }
                lo -= 1;
            }
            while hi > 0 && ps[hi - 1] * ps[hi - 1] > v {
                hi -= 1;
            }
            if lo >= hi {
                continue;
            }
            let mid = largest[i].clamp(lo, hi);
            // sum (a+bp)(a+bq) over p <= q <= v/p, corrected for equal factors.
            let collect = |l: usize, r: usize| -> (u64, u64, u64) {
                let [count, mix, prod] = moments(v, &ps[l..r], &recip[l..r], &table, modulus);
                let tr = |x: usize| (x as u64) * x.saturating_sub(1) as u64 / 2;
                let dc = count - (tr(r) - tr(l));
                let ds = (prod + modulus + prefix[l][1] - prefix[r][1]) % modulus;
                let f = (aa * (count % modulus) + ab * mix + bb * prod + modulus + prefix[l][2]
                    - prefix[r][2])
                    % modulus;
                (dc, ds, f)
            };
            let (c1, s1, _) = collect(lo, mid);
            let (c2, s2, f) = collect(mid, hi);
            // At row j = ip we need corrections from primes strictly below p.
            // Among divisors of j only the largest can intersect this lookup range.
            before[i] = if mid > lo && mid == largest[i] {
                let p = ps[mid - 1];
                let cell = table[((v / p - 1) / 2) as usize];
                let c = cell as u32 as u64;
                let s = cell >> 32;
                [
                    c1 - (c - (mid - 1) as u64),
                    (s1 + modulus - p * (s + modulus - prefix[mid - 1][0]) % modulus) % modulus,
                ]
            } else {
                [c1, s1]
            };
            sub[i] = [c1 + c2, (s1 + s2) % modulus];
            fsum[i] = (fsum[i] + f) % modulus;
        }
        drop(table);
        // Finish the ordinary prime sieve on the remaining large quotients.
        for (k, &p) in ps.iter().enumerate() {
            for i in 1..=(d / p).min(n / p / p) as usize {
                let j = i * p as usize;
                let [c, s] = if k + 1 == largest[j] {
                    before[j]
                } else {
                    [0, 0]
                };
                cnt[i] -= cnt[j] - c - k as u64;
                sum[i] = (sum[i] + p * (modulus * 2 + prefix[k][0] + s - sum[j])) % modulus;
            }
            if k < len {
                for (i, &[c, s]) in
                    (d as usize / p as usize + 1..).zip(&sparse[offsets[k]..offsets[k + 1]])
                {
                    cnt[i] -= c as u64;
                    sum[i] = (sum[i] + p * (modulus - s as u64)) % modulus;
                }
            }
        }
        for i in 1..size {
            let c = cnt[i] - sub[i][0];
            let s = (sum[i] + modulus - sub[i][1]) % modulus;
            fsum[i] = (fsum[i] + a * (c % modulus) + b * s) % modulus;
        }

        // In descending prime order, row i only needs primes above the
        // largest factor of i. The row for ip^e is then already complete.
        for (k, &p) in ps.iter().enumerate().rev() {
            let mut q = p;
            let mut e = 1;
            while q <= d && q * p <= n {
                let w = power(p, e);
                let next = power(p, e + 1);
                for i in 1..=(d / q).min(n / q / p) as usize {
                    if largest[i] <= k {
                        fsum[i] = (fsum[i]
                            + w * (fsum[i * q as usize] + modulus - prefix[k + 1][3])
                            + next)
                            % modulus;
                    }
                }
                q *= p;
                e += 1;
            }
        }

        MInt::from((fsum[1] + 1) % modulus)
    }

    struct Rows {
        fsum: Vec<u64>,
        sparse: Vec<[u32; 2]>,
        offsets: Vec<usize>,
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn sieve(
        n: u64,
        d: u64,
        primes: &PrimeList,
        ps: &[u64],
        largest: &[usize],
        modulus: u64,
        power: &mut impl FnMut(u64, u32) -> u64,
    ) -> Rows {
        let size = largest.len();
        let len = ps.len();
        let y = n / (d + 1);
        let mut eligible = vec![0u64; size.div_ceil(64)];
        let mut fsum = vec![0; size];

        let mut offsets = Vec::with_capacity(len + 1);
        offsets.push(0);
        for &p in &ps[..len] {
            offsets.push(
                offsets.last().unwrap() + d.min(n / p / p / p).saturating_sub(d / p) as usize,
            );
        }
        // Row k stores the prefix count and sum for d/p < i <= min(d,n/p^3).
        let mut sparse = vec![[0u32; 2]; offsets[len]];
        advise_huge_pages(&mut sparse);
        // Queries with ip > d and v = n/i >= p^3 need the partially sieved
        // cofactor prefix through floor(v/p). Sweep it in blocks, retaining only
        // smaller cofactors that can still be multiplied by a prime >= 7.
        const TILE: usize = 64;
        let span = (GROUP / 8 * 30 * TILE) as u64;
        let mut states = Rough::new(span.min(y));
        let mut children = vec![(0u32, 0u32); slot(y / 7)];
        let mut tailprimes = primes
            .primes_lte(y as u32)
            .map(u64::from)
            .skip_while(|&p| p * p <= y || p <= 5)
            .peekable();
        let mut fc = vec![0u64; len + 1];
        let mut cc = vec![[0u64; 2]; len + 1];
        // The wheel excludes 2, 3 and 5. Count their rough cofactors by
        // inclusion-exclusion and expand their powers for the weighted queries.
        let mut special = Vec::new();
        for (k, &p) in ps.iter().enumerate().take_while(|&(_, &p)| p <= 5) {
            let mut r = n / p;
            let mut hi = d / p;
            let mut e = 1;
            while r >= p {
                let w = power(p, e);
                let next = power(p, e + 1);
                let end = d.min(if e == 1 { r / (p * p) } else { r / p });
                for i in hi + 1..=end {
                    if largest[i as usize] <= k {
                        let cell = &mut fsum[i as usize];
                        let smooth = wheel(r / i, i as usize, w, p, modulus, power, &mut special);
                        *cell = (*cell + next + smooth) % modulus;
                    }
                }
                e += 1;
                r /= p;
                hi /= p;
            }
            for (i, slot) in (d / p + 1..).zip(&mut sparse[offsets[k]..offsets[k + 1]]) {
                let x = n / p / i;
                let tri = |n: u64| n * (n + 1) / 2 % modulus;
                let mut c = x - 1;
                let mut s = (tri(x) + modulus - 1) % modulus;
                if p >= 3 {
                    c -= x / 2;
                    s = (s + modulus * 2 - tri(x / 2) * 2) % modulus;
                }
                if p >= 5 {
                    c -= x / 3 - x / 6;
                    s = (s + modulus * 3 - tri(x / 3) * 3 + tri(x / 6) * 6) % modulus;
                }
                *slot = [c as u32, s as u32];
            }
        }
        special.sort_unstable_by_key(|e| e.0);
        let mut special = special.into_iter().peekable();
        let mut small = 0u64;

        // Group rows by the prime at which their cofactor restriction changes.
        let mut heads = vec![Vec::new(); len + 1];
        for i in 1..size {
            if largest[i] < len {
                heads[largest[i]].push(i);
            }
        }
        for base in (0..y).step_by(span as usize) {
            let right = y.min(base + span);
            states.clear();
            while let Some(p) = tailprimes.next_if(|&p| p <= right) {
                let w = power(p, 1);
                states.add(p - base, w, modulus);
                if p <= y / 7 {
                    children[slot(p) - 1] = (p as u32, w as u32);
                }
            }
            // Before inserting p, the active entries have least prime > p.
            // After insertion, the same data gives the sieve counts for least prime >= p.
            let mut totals = states.prepare();
            eligible.fill(0);
            for ids in &heads[..len] {
                for &i in ids {
                    eligible[i / 64] |= 1 << (i % 64);
                }
            }
            for k in (3..len).rev() {
                for &i in &heads[k + 1] {
                    eligible[i / 64] &= !(1 << (i % 64));
                }
                let p = ps[k];
                if p > right {
                    continue;
                }
                let mut q = p;
                let mut e = 1;
                let mut r = n / p;
                if p * p <= right || d / p > 0 {
                    while r >= p {
                        let a = (d / q).max(r / (right + 1));
                        let b = d
                            .min(r / (base + 1))
                            .min(if e == 1 { r / (p * p) } else { r / p });
                        if a < b {
                            let w = power(p, e);
                            let next = power(p, e + 1);
                            let start = (a as usize + 1) / 64;
                            for (j, &bits) in
                                eligible[..=b as usize / 64].iter().enumerate().skip(start)
                            {
                                let mut mask = bits
                                    & (!0u64 << (a as usize + 1).saturating_sub(j * 64))
                                    & (!0u64 >> ((j * 64 + 63).saturating_sub(b as usize)));
                                while mask != 0 {
                                    let i = (j * 64) as u64 + mask.trailing_zeros() as u64;
                                    mask &= mask - 1;
                                    let x = r / i;
                                    let f = (states.get(x - base) + fc[k]) % modulus;
                                    let cell = &mut fsum[i as usize];
                                    *cell = (*cell + w * f + next) % modulus;
                                }
                            }
                        }
                        q *= p;
                        r /= p;
                        e += 1;
                    }
                }
                fc[k] = (fc[k] + totals.2) % modulus;
                if p * p <= right || p > base {
                    let mut q = p;
                    let mut e = 1;
                    while q <= right {
                        let w = power(p, e);
                        if q > base {
                            states.add(q - base, w, modulus);
                            if q <= y / 7 {
                                children[slot(q) - 1] = (p as u32, w as u32);
                            }
                        }
                        for j in slot((base / q).max(p))..slot(right / q) {
                            let (least, val) = children[j];
                            if least as u64 <= p {
                                continue;
                            }
                            let z = value(j) * q;
                            let w = w * val as u64 % modulus;
                            states.add(z - base, w, modulus);
                            if z <= y / 7 {
                                children[slot(z) - 1] = (p as u32, w as u32);
                            }
                        }
                        e += 1;
                        q *= p;
                    }
                    totals = states.prepare();
                }
                let r = n / p;
                let a = (d / p).max(r / (right + 1));
                let end = d.min(r / (base + 1)).min(r / (p * p));
                for i in a + 1..=end {
                    let x = r / i;
                    let [c, s] = states.query(x - base);
                    sparse[offsets[k] + (i - d / p - 1) as usize] = [
                        (cc[k][0] + c) as u32,
                        ((cc[k][1] + base * c + s) % modulus) as u32,
                    ];
                }
                cc[k][0] += totals.0;
                cc[k][1] += totals.1 + base * totals.0;
            }
            while let Some((x, i, w)) = special.next_if(|e| e.0 <= right) {
                fsum[i] = (fsum[i] + (small + states.get(x - base)) % modulus * w) % modulus;
            }
            small = (small + totals.2) % modulus;
        }

        Rows {
            fsum,
            sparse,
            offsets,
        }
    }

    #[inline]
    fn wheel(
        x: u64,
        i: usize,
        w: u64,
        p: u64,
        modulus: u64,
        power: &mut impl FnMut(u64, u32) -> u64,
        special: &mut Vec<(u64, usize, u64)>,
    ) -> u64 {
        if p >= 5 {
            if x >= 7 {
                special.push((x, i, w));
            }
            return 0;
        }
        let q = if p == 2 { 3 } else { 5 };
        let mut fs = 0;
        let mut r = x;
        let mut e = 0;
        while r >= 1 {
            let wt = if e == 0 { w } else { w * power(q, e) % modulus };
            if e > 0 {
                fs += wt;
            }
            fs += wheel(r, i, wt, q, modulus, power, special);
            e += 1;
            r /= q;
        }
        fs
    }

    // For p^2 <= v < p^3 the remaining factor can only be prime. Collect
    // count, mixed and product terms of (a+bp)(a+bq) from the same reads.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn moments(v: u64, ps: &[u64], recip: &[f64], table: &[u64], modulus: u64) -> [u64; 3] {
        let (mut count, mut mix, mut prod) = (0u64, 0u64, 0u64);
        // Each batch adds at most 4096 * 2^22 * (2^30 - 1) = 2^64 - 2^34
        // to prod, leaving room for the previous residue. p * count <= v <= 2^44.
        for (seg, inv) in ps.chunks(4096).zip(recip.chunks(4096)) {
            let vv = _mm256_set1_pd(v as f64);
            let mut c = _mm256_setzero_si256();
            let mut u = c;
            let mut t = c;
            let (blocks, tail) = seg.as_chunks::<4>();
            for (&block, &inv) in blocks.iter().zip(inv.as_chunks::<4>().0) {
                // Rounding upward prevents underestimation; the error is < 4v/(2^52 p) < 1/p.
                // SAFETY: all vectors and arrays below have the same lane layouts.
                let (pp, lookup) = unsafe {
                    let z =
                        _mm256_cvttpd_epi32(_mm256_mul_pd(vv, transmute::<[f64; 4], __m256d>(inv)));
                    let key = _mm_srli_epi32::<1>(_mm_sub_epi32(z, _mm_set1_epi32(1)));
                    let ids: [u32; 4] = transmute(key);
                    (
                        transmute::<[u64; 4], __m256i>(block),
                        transmute::<[u64; 4], __m256i>(ids.map(|i| table[i as usize])),
                    )
                };
                let sums = _mm256_srli_epi64::<32>(lookup);
                c = _mm256_add_epi64(c, _mm256_and_si256(lookup, _mm256_set1_epi64x(0xffffffff)));
                u = _mm256_add_epi64(u, _mm256_add_epi64(sums, _mm256_mul_epu32(pp, lookup)));
                t = _mm256_add_epi64(t, _mm256_mul_epu32(pp, sums));
            }
            count += horizontal(c);
            mix += horizontal(u);
            prod += horizontal(t);
            for &p in tail {
                let cell = table[((v / p - 1) / 2) as usize];
                let c = cell as u32 as u64;
                let s = cell >> 32;
                count += c;
                mix += p * c + s;
                prod += p * s;
            }
            prod %= modulus;
            mix %= modulus;
        }
        [count, mix, prod]
    }

    // Each block spans 3840 integers coprime to 30 at 1024 candidate positions.
    // The sum of their offsets is 1,966,080 < 2^21. Packing the count above
    // these bits keeps an entire block below 2^32.
    const STEP: usize = 32;
    const GROUP: usize = 1024;
    const SHIFT: usize = 21;
    const MASK: u32 = (1 << SHIFT) - 1;
    const RESIDUES: [u64; 8] = [1, 7, 11, 13, 17, 19, 23, 29];

    #[inline]
    fn slot(x: u64) -> usize {
        const RANK: [u8; 30] = {
            let mut rank = [0; 30];
            let mut i = 0;
            while i < 30 {
                let mut j = 0;
                while j < 8 && RESIDUES[j] <= i as u64 {
                    j += 1;
                }
                rank[i] = j as u8;
                i += 1;
            }
            rank
        };
        (x / 30 * 8) as usize + RANK[(x % 30) as usize] as usize
    }

    #[inline]
    fn value(j: usize) -> u64 {
        j as u64 / 8 * 30 + RESIDUES[j % 8]
    }

    struct Rough {
        flags: Vec<u32>,
        vals: Vec<u32>,
        parts: Vec<u32>,
        sums: Vec<u32>,
        groups: Vec<u32>,
        total: Vec<u64>,
        counts: Vec<[u64; 2]>,
        f: Vec<u64>,
    }

    impl Rough {
        #[inline]
        fn new(span: u64) -> Self {
            let len = slot(span) / GROUP + 1;
            Self {
                flags: vec![0; len * GROUP],
                vals: vec![0; len * GROUP],
                parts: vec![0; len * GROUP / STEP],
                sums: vec![0; len * GROUP / STEP],
                groups: vec![0; len],
                total: vec![0; len],
                counts: vec![[0; 2]; len],
                f: vec![0; len],
            }
        }

        #[inline]
        fn clear(&mut self) {
            self.flags.fill(0);
            self.vals.fill(0);
            self.parts.fill(0);
            self.sums.fill(0);
            self.groups.fill(0);
            self.total.fill(0);
        }

        #[inline]
        fn add(&mut self, n: u64, w: u64, modulus: u64) {
            let j = slot(n) - 1;
            let g = j / GROUP;
            let z = (1 << SHIFT) + (n - g as u64 * (GROUP / 8 * 30) as u64) as u32;
            self.flags[j] = z;
            self.vals[j] = w as u32;
            self.parts[j / STEP] += z;
            let x = self.sums[j / STEP] + w as u32;
            self.sums[j / STEP] = x.min(x.wrapping_sub(modulus as u32));
            self.groups[g] += z;
            self.total[g] += w;
        }

        #[inline]
        fn prepare(&mut self) -> (u64, u64, u64) {
            let (mut cnt, mut sum, mut f) = (0, 0, 0);
            for i in 0..self.groups.len() {
                self.counts[i] = [cnt, sum];
                self.f[i] = f;
                let g = self.groups[i];
                let c = (g >> SHIFT) as u64;
                cnt += c;
                sum += c * (i * GROUP / 8 * 30) as u64 + u64::from(g & MASK);
                f += self.total[i];
            }
            (cnt, sum, f)
        }

        #[inline]
        #[target_feature(enable = "avx2")]
        fn query(&self, x: u64) -> [u64; 2] {
            let i = slot(x);
            let g = i / GROUP;
            let v = _mm256_add_epi32(masked(&self.parts, i / STEP), masked(&self.flags, i));
            let a = _mm_add_epi32(_mm256_extracti128_si256::<1>(v), _mm256_castsi256_si128(v));
            let b = _mm_add_epi32(a, _mm_shuffle_epi32::<0x4e>(a));
            let extra = _mm_cvtsi128_si32(_mm_add_epi32(b, _mm_shuffle_epi32::<0xb1>(b))) as u32;
            let [cnt, sum] = self.counts[g];
            let c = u64::from(extra >> SHIFT);
            [
                cnt + c,
                sum + c * (g * GROUP / 8 * 30) as u64 + u64::from(extra & MASK),
            ]
        }

        #[inline]
        #[target_feature(enable = "avx2")]
        fn get(&self, x: u64) -> u64 {
            let i = slot(x);
            let g = i / GROUP;
            // Each masked sum holds at most four residues below 2^30 per lane.
            let widen = |z| {
                _mm256_add_epi64(
                    _mm256_srli_epi64::<32>(z),
                    _mm256_and_si256(z, _mm256_set1_epi64x(0xffffffff)),
                )
            };
            let sums = widen(masked(&self.sums, i / STEP));
            let vals = widen(masked(&self.vals, i));
            self.f[g] + horizontal(_mm256_add_epi64(sums, vals))
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn horizontal(v: __m256i) -> u64 {
        // SAFETY: the vector holds four u64 lanes.
        unsafe { transmute::<__m256i, [u64; 4]>(v) }
            .into_iter()
            .sum()
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn masked(xs: &[u32], j: usize) -> __m256i {
        let parts = &xs.as_chunks::<STEP>().0[j / STEP];
        let v = _mm256_set1_epi32((j % STEP) as i32);
        let mut a = _mm256_setzero_si256();
        for (k, &part) in parts.as_chunks::<8>().0.iter().enumerate() {
            let m = _mm256_add_epi32(
                _mm256_set1_epi32(k as i32 * 8),
                _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7),
            );
            // SAFETY: the vector holds eight u32 lanes.
            let block = unsafe { transmute::<[u32; 8], __m256i>(part) };
            a = _mm256_add_epi32(a, _mm256_and_si256(block, _mm256_cmpgt_epi32(v, m)));
        }
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::{
        mint_basic::{DynMIntU32, Modulo2},
        montgomery::{MInt469762049 as M, Modulo469762049, Modulo998244353},
    };

    #[test]
    fn linear_prime_values() {
        fn check<Mod>()
        where
            Mod: MIntDotProduct + MIntConvert<u64>,
        {
            let a = MInt::<Mod>::from(469762048u64);
            let b = MInt::from(123456789u64);
            let power = |p: u64, e: u32| a * MInt::from(u64::from(e)) + b * MInt::from(p.pow(e));
            let mut expected = MInt::from(0u64);
            for n in 1..=32768u64 {
                let mut rest = n;
                let mut value = MInt::from(1u64);
                for p in 2..=n.isqrt() {
                    if p * p > rest {
                        break;
                    }
                    let mut e = 0;
                    while rest.is_multiple_of(p) {
                        rest /= p;
                        e += 1;
                    }
                    if e > 0 {
                        value *= power(p, e);
                    }
                }
                if rest > 1 {
                    value *= power(rest, 1);
                }
                expected += value;
                if n <= 512
                    || n.is_power_of_two()
                    || n.abs_diff(2048) == 1
                    || n.abs_diff(129 * 129) <= 1
                    || n % 1024 == 37
                    || matches!(
                        n,
                        624 | 625 | 626 | 2400 | 2401 | 2402 | 16806 | 16807 | 16808
                    )
                {
                    let sum = DirichletPrefixSums::multiplicative_sum_linear(n, a, b, |p, e| {
                        assert!(e >= 2);
                        power(p, e)
                    });
                    assert_eq!(sum, expected, "n={n}");
                }
            }
        }
        check::<Modulo2>();
        check::<Modulo469762049>();
        check::<Modulo998244353>();
    }

    #[test]
    fn linear_prime_segments() {
        for n in [2_000_000_000u64, 4_294_967_295] {
            let sum = DirichletPrefixSums::multiplicative_sum_linear(
                n,
                M::from(0u64),
                M::from(1u64),
                |p, e| M::from(p.pow(e)),
            );
            assert_eq!(sum, M::from(n * (n + 1) / 2));
        }
        // The first row spans more than 4096 primes in the mixed term.
        let n = 2_500_000_000;
        let expected = DirichletPrefixSums::from_fn(n, |x| {
            let x = i128::from(x);
            [x, x * (x + 1) / 2]
        })
        .prime_prefix_sums::<ArrayOperation<AdditiveOperation<_>, 2>>(|[_, p], [count, sum]| {
            [*count, *p * *sum]
        })
        .map(|[count, sum]| -count - sum)
        .multiplicative_sum::<AddMulOperation<_>>(|p, e| -i128::from(e) - i128::from(p).pow(e));
        for modulus in [(1 << 29) - 1, 1 << 29, (1 << 29) + 1, (1 << 30) - 1] {
            DynMIntU32::set_mod(modulus);
            let a = DynMIntU32::from(modulus - 1);
            let actual = DirichletPrefixSums::multiplicative_sum_linear(n, a, a, |p, e| {
                -DynMIntU32::from(u64::from(e) + p.pow(e))
            });
            assert_eq!(actual, DynMIntU32::from(expected), "modulus={modulus}");
        }
        DynMIntU32::set_mod(1_000_000_007);
    }
}
