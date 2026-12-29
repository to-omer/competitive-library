use super::super::Xorshift;
#[cfg(target_arch = "x86_64")]
use super::super::montgomery_simd::{Montgomery, montgomery_mul_256_canon};
use super::{FormalPowerSeries, MInt, MIntConvert, NttReuse, One, Zero};

const MAX_ODD_PER_DEGREE: usize = 80;
const MAX_COSETS: usize = 160;
const GEOMETRIC_THRESHOLD: usize = 1536;

impl<M, C> FormalPowerSeries<MInt<M>, C>
where
    M: MIntConvert<usize>,
    C: NttReuse<T = Vec<MInt<M>>>,
    C::F: Clone,
{
    /// Distinct roots of a nonzero polynomial over a prime field, in arbitrary order.
    pub fn roots(self) -> Vec<MInt<M>> {
        self.roots_with_rng(&mut Xorshift::new())
    }

    fn roots_with_rng(mut self, rng: &mut Xorshift) -> Vec<MInt<M>> {
        self.trim_tail_zeros();
        let zeros = self
            .iter()
            .position(|x| !x.is_zero())
            .expect("zero polynomial");
        let mut roots = Vec::new();
        if zeros != 0 {
            roots.push(MInt::zero());
            self.data.drain(..zeros);
        }
        let p = M::mod_into();
        let degree = self.length() - 1;
        if degree <= 1 {
            if degree == 1 {
                roots.push(-self[0] / self[1]);
            }
            return roots;
        }
        let order = p - 1;
        let rank = order.trailing_zeros();
        let odd = order >> rank;
        // Bound both the number of cosets and the number of field elements per coefficient.
        if let Some(generator) = C::PRIMITIVE_ROOT
            && rank >= 6
            && order.div_ceil(MAX_COSETS) <= degree.min(C::MAX_CYCLIC_LEN / 16)
        {
            let generator = MInt::from(generator);
            let points = Self::powers(generator, 16 * odd);
            let log = rank - 4;
            let lift = if Self::packed_cosets() {
                Self::lift_roots::<8>
            } else {
                Self::lift_roots::<1>
            };
            let found = lift(
                self.data,
                Vec::new(),
                generator,
                0,
                log,
                &points,
                &mut roots,
            );
            roots.extend(found);
        } else if let Some(generator) = C::PRIMITIVE_ROOT
            && self.length() <= C::MAX_CYCLIC_LEN / 2
            && odd.div_ceil(MAX_ODD_PER_DEGREE) <= degree
            && odd <= C::MAX_CYCLIC_LEN / 4
        {
            // The degree is below p, so dividing by gcd(f, f') leaves
            // each irreducible factor once.
            let repeated = self.clone().gcd(self.clone().diff());
            if repeated.length() > 1 {
                self /= repeated;
            }
            // A translation prevents structured pairs such as r, -r from
            // coalescing at every level. All preimages must be nonzero.
            let shift = loop {
                let x = MInt::from(rng.rand(p as u64) as usize);
                if !self.eval(x).is_zero() {
                    break x;
                }
            };
            let start = roots.len();
            self.taylor_shift(shift)
                .graeffe_roots(MInt::from(generator), odd, rank, &mut roots);
            for x in &mut roots[start..] {
                *x += shift;
            }
        } else {
            // x^p - x contains each linear factor exactly once.
            let mut powers = if degree > p {
                Self::one() << p
            } else {
                self.clone().pow_mod(p)
            };
            if powers.length() < 2 {
                powers.resize(2);
            }
            powers[1] -= MInt::one();
            self.gcd(powers).split_roots(rng, &mut roots);
        }
        roots
    }

    fn split_roots(self, rng: &mut Xorshift, roots: &mut Vec<MInt<M>>) {
        if self.length() <= 1 {
            return;
        }
        if self.length() == 2 {
            roots.push(-self[0] / self[1]);
            return;
        }
        let p = M::mod_into();
        loop {
            let shift = MInt::from(rng.rand(p as u64) as usize);
            let shifted = self.clone().taylor_shift(-shift);
            let residues = shifted.clone().pow_mod(p / 2) - MInt::one();
            let factor = shifted.gcd(residues);
            if factor.length() > 1 && factor.length() < self.length() {
                let factor = factor.taylor_shift(shift);
                let other = self / factor.clone();
                factor.split_roots(rng, roots);
                other.split_roots(rng, roots);
                return;
            }
        }
    }

    fn powers(ratio: MInt<M>, n: usize) -> Vec<MInt<M>> {
        let mut powers = Vec::with_capacity(n);
        let mut x = MInt::one();
        for _ in 0..n {
            powers.push(x);
            x *= ratio;
        }
        powers
    }

    fn packed_cosets() -> bool {
        #[cfg(target_arch = "x86_64")]
        let packed = C::max_interleaved_width() >= 8
            && M::mod_into() < 1 << 30
            && M::montgomery_words(&mut []).is_some()
            && is_x86_feature_detected!("avx2");
        #[cfg(not(target_arch = "x86_64"))]
        let packed = false;
        packed
    }

    fn lift_plan(length: usize, odd: usize, rank: u32, packed: bool) -> (u32, u32, bool) {
        let (max_step, tree_threshold) = if packed {
            (7, 28_672)
        } else {
            let max_step = if length > 4096 { 8 } else { 6 };
            let tree_threshold = if C::max_interleaved_width() > 1 {
                20_992
            } else {
                32_768
            };
            (max_step, tree_threshold)
        };
        // A larger first layer pays off when packed scans need multiple levels.
        let wide = packed && (8192..=(odd << rank) / (16 << 7)).contains(&length);
        let width = if odd >= GEOMETRIC_THRESHOLD {
            (8 * length / odd).max(1)
        } else {
            let oversampling = if wide { 24 } else { 16 };
            (oversampling * length / odd).max(4)
        };
        let first = width.ilog2().min((C::MAX_CYCLIC_LEN / 2 / odd).ilog2());
        let level = rank - first;
        let tree = length >= tree_threshold;
        let max_step = if tree { 2 } else { max_step };
        let step = level.div_ceil(level.div_ceil(max_step));
        (first, step, tree)
    }

    fn graeffe_roots(self, generator: MInt<M>, odd: usize, rank: u32, roots: &mut Vec<MInt<M>>) {
        let length = self.length();
        let size = length.next_power_of_two();
        let packed = Self::packed_cosets();
        let (first, step, tree) = Self::lift_plan(length, odd, rank, packed);
        let mut level = rank - first;
        let transform = |a| {
            if C::use_block_halving(size) {
                C::transform(a, 2 * size)
            } else {
                C::transform_ntt(a, 2 * size)
            }
        };
        let inverse = |a| {
            if C::use_block_halving(size) {
                C::inverse_transform(a, length)
            } else {
                C::inverse_transform_ntt(a, length)
            }
        };
        let mut halve = C::rational_halver();
        let mut layers = vec![(0, self.data.clone())];
        let mut h = transform(self.clone().diff().data);
        let mut g = transform(self.data);
        // G(x^2) = F(x)F(-x). Propagate the derivative of F(x + t) at t = 0,
        // dividing by two at each squaring. A simple image y then recovers its
        // unique preimage as y G'(y) / tangent(y).
        for i in 1..=level {
            (h, g) = halve(h, g, false);
            if i == level {
                break;
            }
            if i % step == 0 {
                layers.push((i, inverse(g.clone())));
            }
            h = C::double_halved(h);
            g = C::double_halved(g);
        }
        let mut points = Self::powers(generator, odd);
        #[cfg(target_arch = "x86_64")]
        let avx2 = !packed && is_x86_feature_detected!("avx2");
        let mut lift = |f, h, i, log, points: &[MInt<M>]| {
            #[cfg(target_arch = "x86_64")]
            if packed && log >= 2 {
                return Self::lift_roots::<8>(f, h, generator, i, log, points, roots);
            }
            #[cfg(target_arch = "x86_64")]
            if avx2 {
                // SAFETY: AVX2 was detected above.
                return unsafe { Self::lift_roots_avx2(f, h, generator, i, log, points, roots) };
            }
            Self::lift_roots::<1>(f, h, generator, i, log, points, roots)
        };
        points = lift(inverse(g), inverse(h), level, first, &points);
        while let Some((i, lower)) = layers.pop() {
            if points.is_empty() {
                break;
            }
            points = if tree {
                let ratio = generator.pow((M::mod_into() - 1) >> level);
                let powers = Self::powers(ratio, 1 << (level - i));
                let candidates: Vec<_> = points
                    .iter()
                    .flat_map(|&b| powers.iter().map(move |&x| b * x))
                    .collect();
                let images: Vec<_> = candidates.iter().map(|&b| b.pow(1 << i)).collect();
                candidates
                    .into_iter()
                    .zip(Self::from_vec(lower).multipoint_evaluation(&images))
                    .filter_map(|(x, y)| y.is_zero().then_some(x))
                    .collect()
            } else {
                lift(lower, Vec::new(), i, level - i, &points)
            };
            level = i;
        }
        roots.extend(points);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn lift_roots_avx2(
        f: Vec<MInt<M>>,
        h: Vec<MInt<M>>,
        generator: MInt<M>,
        level: u32,
        log: u32,
        points: &[MInt<M>],
        roots: &mut Vec<MInt<M>>,
    ) -> Vec<MInt<M>> {
        Self::lift_roots::<1>(f, h, generator, level, log, points, roots)
    }

    #[inline(always)]
    fn lift_roots<const W: usize>(
        f: Vec<MInt<M>>,
        h: Vec<MInt<M>>,
        generator: MInt<M>,
        level: u32,
        log: u32,
        points: &[MInt<M>],
        roots: &mut Vec<MInt<M>>,
    ) -> Vec<MInt<M>> {
        let n = 1 << log;
        let ratio = generator.pow((M::mod_into() - 1) >> (level + log));
        let powers = Self::powers(ratio, n);
        let mut polys = vec![f];
        if !h.is_empty() {
            let derivative = polys[0]
                .iter()
                .enumerate()
                .map(|(i, &x)| x * MInt::from(i))
                .collect();
            polys.extend([derivative, h]);
        }
        let mut next = Vec::new();
        let mut numerators = Vec::new();
        let mut denominators = Vec::new();
        let mut record = |values: &[Vec<MInt<M>>], pos: usize, x| {
            if values.len() > 1 && !values[1][pos].is_zero() {
                numerators.push(values[1][pos]);
                denominators.push(values[2][pos]);
            } else {
                next.push(x);
            }
        };
        // The first layer is a single geometric progression. Evaluating it
        // directly avoids folding every coefficient once per odd coset.
        if polys.len() > 1 && points.len() >= GEOMETRIC_THRESHOLD {
            let r = generator.pow(1 << level);
            let values: Vec<_> = polys
                .into_iter()
                .map(|f| {
                    Self::from_vec(f).multipoint_evaluation_geometric(
                        MInt::one(),
                        r,
                        n * points.len(),
                    )
                })
                .collect();
            for (j, chunk) in values[0].chunks(points.len()).enumerate() {
                for (i, (&y, &x)) in chunk.iter().zip(points).enumerate() {
                    if y.is_zero() {
                        record(&values, j * points.len() + i, x * powers[j]);
                    }
                }
            }
        } else {
            Self::scan_cosets::<W>(&mut polys, level, points, &powers, record);
        }
        for (a, b) in numerators.into_iter().zip(MInt::inv_batch(&denominators)) {
            roots.push(a * b);
        }
        next
    }

    #[inline(always)]
    fn scan_cosets<const W: usize>(
        polys: &mut [Vec<MInt<M>>],
        level: u32,
        points: &[MInt<M>],
        powers: &[MInt<M>],
        mut record: impl FnMut(&[Vec<MInt<M>>], usize, MInt<M>),
    ) {
        let n = powers.len();
        let log = n.ilog2();
        let terms = polys[0].len().div_ceil(n);
        let mut values = vec![vec![MInt::zero(); n * W]; polys.len()];
        // Reduce the polynomials modulo X^n - b^n and scale coefficient j
        // by b^j. The transform then evaluates a whole coset based at b.
        #[cfg(target_arch = "x86_64")]
        let packed: Vec<_> = if W == 8 {
            polys
                .iter_mut()
                .map(|poly| {
                    let mut rows = vec![[0; 4]; terms * (n / 4)];
                    for (i, row) in M::montgomery_words(poly).unwrap().chunks(n).enumerate() {
                        for (dst, src) in rows[i..].iter_mut().step_by(terms).zip(row.chunks(4)) {
                            dst[..src.len()].copy_from_slice(src);
                        }
                    }
                    rows
                })
                .collect()
        } else {
            Vec::new()
        };
        #[cfg(target_arch = "x86_64")]
        let montgomery = Montgomery::new(M::mod_into() as u32);
        #[cfg(target_arch = "x86_64")]
        let mut weights = vec![[MInt::one(); 8]; if W == 8 { terms } else { 0 }];
        #[cfg(target_arch = "x86_64")]
        let mut scales = vec![[MInt::one(); 8]; if W == 8 { n } else { 0 }];
        let coefficients: Vec<Vec<u32>> = if W == 1 {
            polys
                .iter()
                .map(|f| f.iter().map(|&x| usize::from(x) as u32).collect())
                .collect()
        } else {
            Vec::new()
        };
        let max = (M::mod_into() - 1) as u64;
        // Each block starts with the previous residue, at most max.
        let block = ((u64::MAX - max) / (max * max)).min(terms as u64) as usize;
        let mut sums = vec![0u64; if W == 1 { n } else { 0 }];
        for chunk in points.chunks(W) {
            let mut bases = [MInt::one(); W];
            for (b, &point) in bases.iter_mut().zip(chunk) {
                *b = point.pow(1 << level);
            }
            if W == 1 {
                let b = bases[0];
                let step = b.pow(n);
                for (poly, v) in coefficients.iter().zip(&mut values) {
                    sums.fill(0);
                    let mut w = MInt::one();
                    for tile in poly.chunks(block * n) {
                        for row in tile.chunks(n) {
                            let weight = usize::from(w) as u32;
                            for (x, &a) in sums.iter_mut().zip(row) {
                                *x += u64::from(a) * u64::from(weight);
                            }
                            w *= step;
                        }
                        for x in &mut sums {
                            *x %= M::mod_into() as u64;
                        }
                    }
                    let mut scale = MInt::one();
                    for (x, &y) in v.iter_mut().zip(&sums) {
                        *x = MInt::from(y as usize) * scale;
                        scale *= b;
                    }
                }
            } else {
                #[cfg(target_arch = "x86_64")]
                // SAFETY: `packed_cosets` requires AVX2 for W = 8.
                unsafe {
                    Self::fold_cosets(
                        montgomery,
                        &mut bases,
                        &packed,
                        &mut weights,
                        &mut scales,
                        &mut values,
                    );
                }
            }
            for v in &mut values {
                C::transform_interleaved(v, W, false);
            }
            for (j, row) in values[0].as_chunks::<W>().0.iter().enumerate() {
                if !row.iter().fold(false, |any, x| any | x.is_zero()) {
                    continue;
                }
                for (t, (&y, &point)) in row.iter().zip(chunk).enumerate() {
                    if !y.is_zero() {
                        continue;
                    }
                    let index = j.reverse_bits() >> (usize::BITS - log);
                    record(&values, W * j + t, point * powers[index]);
                }
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn fold_cosets(
        montgomery: Montgomery,
        bases: &mut [MInt<M>],
        polys: &[Vec<[u32; 4]>],
        weights: &mut [[MInt<M>; 8]],
        scales: &mut [[MInt<M>; 8]],
        values: &mut [Vec<MInt<M>>],
    ) {
        use std::arch::x86_64::*;
        let p = montgomery.modulus;
        let m = _mm256_set1_epi32(p as i32);
        let r = _mm256_set1_epi32(montgomery.neg_inverse as i32);
        let weights = M::montgomery_words(weights.as_flattened_mut())
            .unwrap()
            .as_chunks_mut::<8>()
            .0;
        let scales = M::montgomery_words(scales.as_flattened_mut())
            .unwrap()
            .as_chunks_mut::<8>()
            .0;
        // SAFETY: bases has eight lanes, and the rows below are complete vectors.
        let mut base =
            unsafe { _mm256_loadu_si256(M::montgomery_words(bases).unwrap()[..8].as_ptr().cast()) };
        for dst in [&mut *scales, &mut *weights] {
            let mut i = 1;
            while i < dst.len() {
                let (lo, hi) = dst.split_at_mut(i);
                for (a, b) in lo.iter().zip(hi) {
                    let x = unsafe { _mm256_loadu_si256(a.as_ptr().cast()) };
                    let y = montgomery_mul_256_canon(x, base, r, m);
                    unsafe {
                        _mm256_storeu_si256(b.as_mut_ptr().cast(), y);
                    }
                }
                base = montgomery_mul_256_canon(base, base, r, m);
                i *= 2;
            }
        }
        // Keep a running sum below 2^59 by replacing its high bits at b
        // with their weight 2^b mod p. For 17 <= p < 2^30 the high part
        // fits in u32, and the folded sum is below p * 2^32.
        let b = p.ilog2() + 29;
        let mask = _mm256_set1_epi64x((1i64 << b) - 1);
        let rem = _mm256_set1_epi32(((1u64 << b) % u64::from(p)) as i32);
        let shift = _mm256_set1_epi64x(i64::from(b));
        let block = 1usize << ((u64::MAX - (1 << 59)) / u64::from(p - 1).pow(2)).ilog2();
        for (poly, out) in polys.iter().zip(values) {
            let out = M::montgomery_words(out).unwrap().as_chunks_mut::<8>().0;
            for (j, part) in poly.chunks_exact(weights.len()).enumerate() {
                let mut even = [_mm256_setzero_si256(); 4];
                let mut odd = even;
                for (rows, powers) in part.chunks(block).zip(weights.chunks(block)) {
                    for (row, w) in rows.iter().zip(powers) {
                        let a = unsafe { _mm256_loadu_si256(w.as_ptr().cast()) };
                        let b = _mm256_srli_epi64::<32>(a);
                        for t in 0..4 {
                            let c = _mm256_set1_epi32(row[t] as i32);
                            even[t] = _mm256_add_epi64(even[t], _mm256_mul_epu32(a, c));
                            odd[t] = _mm256_add_epi64(odd[t], _mm256_mul_epu32(b, c));
                        }
                    }
                    for x in even.iter_mut().chain(&mut odd) {
                        let q = _mm256_srlv_epi64(*x, shift);
                        *x = _mm256_add_epi64(_mm256_and_si256(*x, mask), _mm256_mul_epu32(q, rem));
                    }
                }
                let reduce = |a| _mm256_add_epi64(a, _mm256_mul_epu32(_mm256_mul_epu32(a, r), m));
                for t in 0..4 {
                    let x =
                        _mm256_or_si256(_mm256_srli_epi64::<32>(reduce(even[t])), reduce(odd[t]));
                    let w = unsafe { _mm256_loadu_si256(scales[4 * j + t].as_ptr().cast()) };
                    let z = montgomery_mul_256_canon(x, w, r, m);
                    unsafe {
                        _mm256_storeu_si256(out[4 * j + t].as_mut_ptr().cast(), z);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GEOMETRIC_THRESHOLD, MAX_ODD_PER_DEGREE};
    use crate::{
        math::{
            Convolve, Convolve998244353, FormalPowerSeries, MIntConvolve, NttReuse,
            number_theoretic_transform::Montgomery32NttModulus,
        },
        num::{
            MInt, MIntConvert, One, Zero,
            mint_basic::{Modulo2, Modulo1000000007},
            montgomery::{Modulo998244353, MontgomeryReduction32},
        },
        tools::{Xorshift, testutil::sample_usize},
    };

    struct Modulo<const P: u32>;
    impl<const P: u32> MontgomeryReduction32 for Modulo<P> {
        const MOD: u32 = P;
    }
    impl<const P: u32> Montgomery32NttModulus for Modulo<P> {}

    #[test]
    fn test_roots() {
        fn check<P, C>(max_n: usize)
        where
            P: MIntConvert<usize>,
            C: NttReuse<T = Vec<MInt<P>>>,
            C::F: Clone,
        {
            let mut rng = Xorshift::default();
            let p = P::mod_into();
            let mut sizes = sample_usize(&mut rng, 8, 0..=max_n, 8);
            if let Some(g) = C::PRIMITIVE_ROOT {
                let generator = MInt::<P>::from(g);
                assert_eq!(generator.pow((p - 1) / 2), -MInt::one());
                let odd = (p - 1) >> (p - 1).trailing_zeros();
                let limit = odd.div_ceil(MAX_ODD_PER_DEGREE);
                sizes.extend(limit - 1..=limit + 1);
            }
            for n in sizes {
                let mut shifts = rng.clone();
                let mut f: FormalPowerSeries<MInt<P>, C>;
                let mut expected = Vec::new();
                if p < 1000 {
                    f = (0..n % 8).map(|_| MInt::from(rng.random(0..p))).collect();
                    f.data.push(-MInt::one());
                    for _ in n % 8..n {
                        f = (&f << 1) - f * MInt::from(rng.random(0..p));
                    }
                    expected.extend((0..p).filter(|&x| f.eval(MInt::from(x)).is_zero()));
                } else {
                    f = FormalPowerSeries::from(-MInt::one());
                    // Force the first shift to hit a root and require a retry.
                    let first = shifts.clone().rand(p as u64) as usize;
                    for i in 0..n {
                        let x = match i % 8 {
                            0 | 1 => first,
                            7 => p - 1,
                            2 | 3 => i / 8 + 2,
                            _ => rng.random(1..p),
                        };
                        expected.push(x);
                        f = (&f << 1) - f * MInt::from(x);
                    }
                    if n.is_multiple_of(3) {
                        f <<= 2;
                        expected.push(0);
                    }
                }
                f.resize(n + 3);
                let mut actual: Vec<usize> = f
                    .roots_with_rng(&mut shifts)
                    .into_iter()
                    .map(Into::into)
                    .collect();
                actual.sort_unstable();
                expected.sort_unstable();
                expected.dedup();
                assert_eq!(actual, expected, "{p} {n}");
            }
        }

        check::<Modulo2, MIntConvolve<Modulo2>>(8);
        check::<Modulo<3>, Convolve<Modulo<3>>>(8);
        check::<Modulo<5>, Convolve<Modulo<5>>>(8);
        // The first Graeffe layer reaches the length limit and leaves one level.
        check::<Modulo<17>, Convolve<Modulo<17>>>(16);
        check::<Modulo<97>, Convolve<Modulo<97>>>(97);
        check::<Modulo<257>, Convolve<Modulo<257>>>(257);
        check::<Modulo<1217>, Convolve<Modulo<1217>>>(32);
        check::<Modulo<2689>, Convolve<Modulo<2689>>>(128);
        check::<Modulo998244353, Convolve998244353>(257);
        check::<Modulo<1049100289>, Convolve<Modulo<1049100289>>>(1024);
        check::<Modulo<2013265921>, Convolve<Modulo<2013265921>>>(129);
        check::<Modulo1000000007, MIntConvolve<Modulo1000000007>>(65);
    }

    #[test]
    fn test_lift_roots() {
        fn check<const P: u32>() {
            type F<const P: u32> = FormalPowerSeries<MInt<Modulo<P>>, Convolve<Modulo<P>>>;
            let g = MInt::<Modulo<P>>::from(<Modulo<P> as Montgomery32NttModulus>::PRIMITIVE_ROOT);
            let n = 8192;
            let (root, ratio) = (g.pow((P as usize - 1) / n), g.pow((P as usize - 1) / 4));
            // For 2013265921 five products overflow u64 at i = 45. At i = n / 4
            // the Montgomery weights for 715939841 are all 715268091. Keeping
            // 61 low bits between blocks of 32 would overflow in block ten.
            // Later layers may hold many points that form no geometric progression.
            let points: Vec<_> = (1..GEOMETRIC_THRESHOLD)
                .chain([n / 4])
                .map(|i| root.pow(i))
                .collect();
            let mut expected: Vec<usize> = points
                .iter()
                .flat_map(|&x| (0..4).map(move |i| (x * ratio.pow(i)).into()))
                .filter(|&x| x != P as usize - 1)
                .collect();
            expected.sort_unstable();
            // The roots of (x^n - 1) / (x + 1). In equal columns an overflow would cancel.
            let f: Vec<_> = [-MInt::one(), MInt::one()]
                .into_iter()
                .cycle()
                .take(n)
                .collect();
            let mut run = vec![F::<P>::lift_roots::<1>(
                f.clone(),
                vec![],
                g,
                0,
                2,
                &points,
                &mut vec![],
            )];
            #[cfg(target_arch = "x86_64")]
            if P < 1 << 30 && is_x86_feature_detected!("avx2") {
                run.push(F::<P>::lift_roots::<8>(
                    f.clone(),
                    vec![],
                    g,
                    0,
                    2,
                    &points,
                    &mut vec![],
                ));
            }
            for r in &mut run {
                let mut r: Vec<usize> = r.iter().map(|&x| x.into()).collect();
                r.sort_unstable();
                assert_eq!(r, expected);
            }
        }
        check::<715939841>();
        check::<2013265921>();
    }

    #[test]
    fn test_graeffe_roots() {
        type F = FormalPowerSeries<MInt<Modulo<2752513>>, Convolve<Modulo<2752513>>>;
        let g = MInt::from(<Modulo<2752513> as Montgomery32NttModulus>::PRIMITIVE_ROOT);
        // gcd(36866, p - 1) = 2. Both roots have the same square.
        let d = 36866;
        let mut f = F::from(-g.pow(d));
        f.resize(d + 1);
        f[d] = MInt::one();
        let mut roots = Vec::new();
        f.graeffe_roots(g, 21, 17, &mut roots);
        roots.sort_unstable_by_key(|&x| usize::from(x));
        assert_eq!(roots, [g, -g]);
    }
}
