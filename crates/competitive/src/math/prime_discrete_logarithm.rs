use super::{
    PrimeList, Unsigned, advise_huge_pages, discrete_logarithm_prime_mod, is_prime, mod_pow,
};
use std::sync::OnceLock;

const UNKNOWN: u32 = u32::MAX;
const DIRECT_LIMIT: u32 = 65_536;
const FAREY_MIN_QUERIES: usize = 70_000;
const SMALL_GEOM_P_LIMIT: u32 = 1 << 24;
const SMALL_GEOM_BITS: u32 = 12;
const SMALL_GEOM_MAX_D: u32 = 64;
const BIG_GEOM_BITS: u32 = 18;
const BIG_GEOM_MAX_D: u32 = 512;

/// Discrete logarithm solver for a fixed prime modulus `p` and primitive root `g`.
#[derive(Debug, Clone)]
pub struct PrimeDiscreteLogarithm {
    p: u32,
    strategy: Strategy,
}

impl PrimeDiscreteLogarithm {
    /// Precomputes tables for a prime `p < 2^31` and a primitive root `g` modulo `p`.
    /// `expected_queries` tunes the precomputation size.
    pub fn new(p: u32, g: u32, expected_queries: usize) -> Self {
        assert!((2..1 << 31).contains(&p), "p must satisfy 2 <= p < 2^31");
        assert!(is_prime(u64::from(p)), "p must be prime");
        assert!((1..p).contains(&g), "g must satisfy 1 <= g < p");
        if p <= DIRECT_LIMIT && expected_queries >= p as usize / 4 {
            let m = p - 1;
            let mut table = vec![0u32; p as usize];
            let step = FixedMul32::new(g, p);
            let mut x = 1u32;
            for e in 0..m {
                table[x as usize] = e;
                x = step.mul(x);
            }
            return Self {
                p,
                strategy: Strategy::Direct(table),
            };
        }
        let s = p.isqrt();
        let small_logs = build_small_logs(p, g, s);
        if expected_queries >= FAREY_MIN_QUERIES {
            let geom = if p >= SMALL_GEOM_P_LIMIT {
                FareyGeometry::big()
            } else {
                FareyGeometry::small()
            };
            if s >= geom.order {
                let farey = FareyTable::new(p, geom, &small_logs);
                return Self {
                    p,
                    strategy: Strategy::Farey(farey),
                };
            }
        }
        Self {
            p,
            strategy: Strategy::Reduced { s, small_logs },
        }
    }

    /// Unique `x` in `0..p - 1` such that `g^x ≡ a (mod p)`, for `1 <= a < p`.
    #[inline]
    pub fn log(&self, a: u32) -> u32 {
        assert!((1..self.p).contains(&a), "a must satisfy 1 <= a < p");
        match &self.strategy {
            Strategy::Direct(table) => table[a as usize],
            Strategy::Reduced { s, small_logs } => reduced_log(a, self.p, *s, small_logs),
            Strategy::Farey(farey) => farey.log_scalar(a),
        }
    }

    /// Discrete logarithms of `values`, matching [`Self::log`] for each element.
    pub fn log_batch(&self, values: impl IntoIterator<Item = u32>) -> Vec<u32> {
        match &self.strategy {
            Strategy::Direct(table) => {
                let p = table.len() as u32;
                values
                    .into_iter()
                    .map(|a| {
                        assert!((1..p).contains(&a), "a must satisfy 1 <= a < p");
                        table[a as usize]
                    })
                    .collect()
            }
            Strategy::Reduced { s, small_logs } => {
                let (p, s) = (self.p, *s);
                values
                    .into_iter()
                    .map(|a| {
                        assert!((1..p).contains(&a), "a must satisfy 1 <= a < p");
                        reduced_log(a, p, s, small_logs)
                    })
                    .collect()
            }
            Strategy::Farey(farey) => farey.log_batch(values),
        }
    }
}

#[derive(Debug, Clone)]
enum Strategy {
    Direct(Vec<u32>),
    Reduced { s: u32, small_logs: Vec<u32> },
    Farey(FareyTable),
}

#[derive(Clone, Copy, Debug)]
struct FixedMul32 {
    factor: u32,
    modulus: u32,
    reciprocal: u32,
}

impl FixedMul32 {
    #[inline]
    fn new(factor: u32, modulus: u32) -> Self {
        Self {
            factor,
            modulus,
            reciprocal: (((factor as u64) << 32) / modulus as u64) as u32,
        }
    }

    #[inline(always)]
    fn mul(self, x: u32) -> u32 {
        let q = ((x as u64 * self.reciprocal as u64) >> 32) as u32;
        let r = x
            .wrapping_mul(self.factor)
            .wrapping_sub(q.wrapping_mul(self.modulus));
        if r >= self.modulus {
            r - self.modulus
        } else {
            r
        }
    }
}

// Rational reconstruction: returns (r, b) with r ≡ b * x (mod p) and 1 <= r, |b| <= s.
#[inline]
fn reduce(x: u32, p: u32, s: u32) -> (u32, i32) {
    let (mut r0, mut r1) = (p, x);
    let (mut b0, mut b1) = (0i32, 1i32);
    while r1 > s {
        let q = r0 / r1;
        let r = r0 - q * r1;
        let b = b0 - (q as i32) * b1;
        r0 = r1;
        r1 = r;
        b0 = b1;
        b1 = b;
    }
    (r1, b1)
}

#[inline]
fn reduced_log(x: u32, p: u32, s: u32, small_logs: &[u32]) -> u32 {
    let m = p - 1;
    let (a, b) = reduce(x, p, s);
    let mut ans = small_logs[a as usize].mod_sub(small_logs[b.unsigned_abs() as usize], m);
    if b < 0 {
        ans = ans.mod_add(m / 2, m);
    }
    ans
}

fn build_small_logs(p: u32, g: u32, s: u32) -> Vec<u32> {
    const MAX_SEEDS: usize = 21;
    let m = p - 1;
    let half = m / 2;
    let mut log = vec![UNKNOWN; s as usize + 1];
    log[1] = 0;

    let prime_list = PrimeList::new(s);
    let mut seed_primes = [0u32; MAX_SEEDS];
    let mut seeds = 0usize;
    for q in prime_list.primes().take_while(|&q| q <= 73) {
        seed_primes[seeds] = q;
        seeds += 1;
    }
    let direct = |x: u32| -> u32 {
        discrete_logarithm_prime_mod(u64::from(g), u64::from(x), u64::from(p))
            .expect("g must be a primitive root modulo p") as u32
    };

    let mut step = 8191 % m;
    if step == 0 {
        step = 1;
    }
    while step.gcd(m) != 1 {
        step += 1;
        if step == m {
            step = 1;
        }
    }
    let next = FixedMul32::new(
        mod_pow(u64::from(g), u64::from(step), u64::from(p)) as u32,
        p,
    );
    if g <= s {
        log[g as usize] = 1;
    }

    let mut factor = vec![0u8; s as usize + 1];
    factor[1] = 255;
    for (j, &pj) in seed_primes[..seeds].iter().enumerate() {
        let pj = pj as usize;
        let mut x = pj;
        while x <= s as usize {
            if factor[x / pj] != 0 {
                factor[x] = (j + 1) as u8;
            }
            x += pj;
        }
    }

    let mut rows = [[0u32; MAX_SEEDS + 1]; MAX_SEEDS];
    let mut pivot = [false; MAX_SEEDS];
    let mut rank = 0usize;

    let subtract = |a: &mut [u32; MAX_SEEDS + 1], b: &[u32; MAX_SEEDS + 1], c: u32| {
        let scale = FixedMul32::new(c, m);
        for j in 0..=seeds {
            a[j] = a[j].mod_sub(scale.mul(b[j]), m);
        }
    };

    let mut add_relation = |mut a: u32, mut b: u32, rhs: u32| -> bool {
        let mut row = [0u32; MAX_SEEDS + 1];
        while a > 1 {
            let j = factor[a as usize] as usize - 1;
            row[j] += 1;
            a /= seed_primes[j];
        }
        while b > 1 {
            let j = factor[b as usize] as usize - 1;
            row[j] = if row[j] == 0 { m - 1 } else { row[j] - 1 };
            b /= seed_primes[j];
        }
        row[seeds] = rhs;
        for j in 0..seeds {
            if pivot[j] && row[j] != 0 {
                let coef = row[j];
                subtract(&mut row, &rows[j], coef);
            }
        }
        let mut c = 0;
        while c < seeds && (pivot[c] || row[c].gcd(m) != 1) {
            c += 1;
        }
        if c == seeds {
            return false;
        }
        let inv = row[c].mod_inv(m);
        let scale = FixedMul32::new(inv, m);
        for z in &mut row[..=seeds] {
            *z = scale.mul(*z);
        }
        for j in 0..seeds {
            if pivot[j] && rows[j][c] != 0 {
                let coef = rows[j][c];
                subtract(&mut rows[j], &row, coef);
            }
        }
        rows[c] = row;
        pivot[c] = true;
        true
    };

    if g <= s && factor[g as usize] != 0 && add_relation(g, 1, 1) {
        rank += 1;
    }
    let (mut x, mut e) = (1u32, 0u32);
    for _ in 0..4096 {
        if rank == seeds {
            break;
        }
        x = next.mul(x);
        e = e.mod_add(step, m);
        let (a, b) = reduce(x, p, s);
        let abs_b = b.unsigned_abs();
        if factor[a as usize] != 0 && factor[abs_b as usize] != 0 {
            let rhs = if b < 0 { e.mod_add(half, m) } else { e };
            if add_relation(a, abs_b, rhs) {
                rank += 1;
            }
        }
    }

    for j in 0..seeds {
        if !pivot[j] {
            log[seed_primes[j] as usize] = direct(seed_primes[j]);
        }
    }
    for c in 0..seeds {
        if pivot[c] {
            let mut val = rows[c][seeds];
            for j in 0..seeds {
                if !pivot[j] && rows[c][j] != 0 {
                    let prod =
                        (rows[c][j] as u64 * log[seed_primes[j] as usize] as u64 % m as u64) as u32;
                    val = val.mod_sub(prod, m);
                }
            }
            log[seed_primes[c] as usize] = val;
        }
    }

    for l in prime_list.primes() {
        if log[l as usize] == UNKNOWN {
            let first = (s + l) / l;
            for t in first..first + 8 {
                if t > s || t as u64 * l as u64 >= p as u64 {
                    break;
                }
                let product = t * l;
                let q = ((p as u64 + product as u64 / 2) / product as u64) as u32;
                let r = p as i64 - q as i64 * product as i64;
                let abs_r = r.unsigned_abs() as u32;
                if q > s
                    || abs_r > s
                    || log[t as usize] == UNKNOWN
                    || log[q as usize] == UNKNOWN
                    || log[abs_r as usize] == UNKNOWN
                {
                    continue;
                }
                let mut val = log[abs_r as usize].mod_sub(log[q as usize], m);
                val = val.mod_sub(log[t as usize], m);
                if r > 0 {
                    val = val.mod_add(half, m);
                }
                log[l as usize] = val;
                break;
            }
        }
        if log[l as usize] == UNKNOWN {
            let (mut x, mut e) = (l, 0u32);
            for _ in 0..1024 {
                x = next.mul(x);
                e = e.mod_add(step, m);
                let (a, b) = reduce(x, p, s);
                let abs_b = b.unsigned_abs();
                if log[a as usize] == UNKNOWN || log[abs_b as usize] == UNKNOWN {
                    continue;
                }
                let mut z = log[a as usize].mod_sub(log[abs_b as usize], m);
                if b < 0 {
                    z = z.mod_add(half, m);
                }
                log[l as usize] = z.mod_sub(e, m);
                break;
            }
        }
        if log[l as usize] == UNKNOWN {
            log[l as usize] = direct(l);
        }
        let log_l = log[l as usize];
        for j in 2..=s / l {
            let lj = log[j as usize];
            if lj != UNKNOWN {
                log[(j * l) as usize] = lj.mod_add(log_l, m);
            }
        }
    }
    log
}

#[derive(Debug)]
struct FareyGeometry {
    bits: u32,
    order: u32,
    max_num: u32,
    desc: Vec<u32>,
}

impl FareyGeometry {
    fn build(bits: u32, max_d: u32) -> Self {
        let unit = 1u32 << bits;
        let half = unit / 2;
        let mut recip = vec![0u32; max_d as usize + 1];
        for d in 1..=max_d {
            recip[d as usize] = ((1u64 << 32).div_ceil(d as u64)) as u32;
        }
        let mut desc = Vec::with_capacity(half as usize + 1);
        let (mut a, mut b, mut c, mut d) = (0u32, 1u32, 1u32, max_d);
        let mut max_num = 0u32;
        let mut order = 1u32;
        for i in 0..=half {
            while (c << bits) < i * d {
                let k = (((max_d + b) as u64 * recip[d as usize] as u64) >> 32) as u32;
                let nc = k * c - a;
                let nd = k * d - b;
                (a, b, c, d) = (c, d, nc, nd);
            }
            let dl = 2 * (i * b - (a << bits));
            let dr = 2 * ((c << bits) - i * d);
            let left = dl + b;
            let right = dr + d;
            let mb = b + d;
            let mid = dl.abs_diff(dr) + mb;
            let (best, best_a, best_b) = if left <= right && left <= mid {
                (left, a, b)
            } else if right <= mid {
                (right, c, d)
            } else {
                (mid, a + c, mb)
            };
            desc.push((best_a << 16) | best_b);
            max_num = max_num.max(best);
            order = order.max(best_b);
        }
        Self {
            bits,
            order,
            max_num,
            desc,
        }
    }

    fn small() -> &'static Self {
        static GEOM: OnceLock<FareyGeometry> = OnceLock::new();
        GEOM.get_or_init(|| Self::build(SMALL_GEOM_BITS, SMALL_GEOM_MAX_D))
    }

    fn big() -> &'static Self {
        static GEOM: OnceLock<FareyGeometry> = OnceLock::new();
        GEOM.get_or_init(|| Self::build(BIG_GEOM_BITS, BIG_GEOM_MAX_D))
    }
}

#[derive(Debug, Clone)]
struct FareyTable {
    p: u32,
    modulus: u32,
    half: u32,
    inv: f32,
    geom: &'static FareyGeometry,
    log_b: Vec<u32>,
    odd: Vec<u32>,
    pow2: [u32; 24],
}

impl FareyTable {
    fn new(p: u32, geom: &'static FareyGeometry, small_logs: &[u32]) -> Self {
        let modulus = p - 1;
        let half = modulus / 2;
        let start = small_logs.len() as u32 - 1;
        let inv = ((1u32 << geom.bits) as f64 / p as f64) as f32;
        // Exact upper bound on |b*x - a*p| including bucket half-width and f32 mul rounding error.
        let main_term = ((geom.max_num as u64 * p as u64).div_ceil(2u64 << geom.bits)) as u32;
        let float_term = ((3u64 * p as u64 * geom.order as u64).div_ceil(1u64 << 25)) as u32;
        let bound = start.max(main_term + float_term + 1);

        let log_b = small_logs[..=geom.order as usize].to_vec();
        let mut pow2 = [0u32; 24];
        for j in 1..pow2.len() {
            pow2[j] = pow2[j - 1].mod_add(small_logs[2], modulus);
        }
        let odd_len = (bound as usize).div_ceil(2);
        let mut odd = vec![0; odd_len];
        advise_huge_pages(&mut odd);
        for x in (1..=start).step_by(2) {
            odd[(x >> 1) as usize] = small_logs[x as usize];
        }
        let i = (start + 1) | 1;
        if i <= bound {
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("avx2") {
                // SAFETY: AVX2 support was verified above.
                unsafe { farey_simd::extend_odd_avx2(p, modulus, half, i, small_logs, &mut odd) };
            } else {
                extend_odd_scalar(p, modulus, half, i, small_logs, &mut odd);
            }
            #[cfg(not(target_arch = "x86_64"))]
            extend_odd_scalar(p, modulus, half, i, small_logs, &mut odd);
        }
        Self {
            p,
            modulus,
            half,
            inv,
            geom,
            log_b,
            odd,
            pow2,
        }
    }

    #[inline]
    fn log_scalar(&self, mut x: u32) -> u32 {
        let neg = x > self.half;
        if neg {
            x = self.p - x;
        }
        let index = (x as f32 * self.inv).round_ties_even() as usize;
        let z = self.geom.desc[index];
        let den = z & 0xffff;
        let r = x
            .wrapping_mul(den)
            .wrapping_sub(self.p.wrapping_mul(z >> 16)) as i32;
        let a = r.unsigned_abs();
        let k = a.trailing_zeros() as usize;
        let lr = self.odd[(a >> (k + 1)) as usize].mod_add(self.pow2[k], self.modulus);
        let mut ans = lr.mod_sub(self.log_b[den as usize], self.modulus);
        if (r < 0) != neg {
            ans = ans.mod_add(self.half, self.modulus);
        }
        ans
    }

    fn log_batch(&self, values: impl IntoIterator<Item = u32>) -> Vec<u32> {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            let mut out: Vec<u32> = values.into_iter().collect();
            // SAFETY: AVX2 support was verified above.
            unsafe { farey_simd::answer_avx2(self, &mut out) };
            return out;
        }
        values
            .into_iter()
            .map(|a| {
                assert!((1..self.p).contains(&a), "a must satisfy 1 <= a < p");
                self.log_scalar(a)
            })
            .collect()
    }
}

fn extend_odd_scalar(
    p: u32,
    modulus: u32,
    half: u32,
    mut i: u32,
    small_logs: &[u32],
    odd: &mut [u32],
) {
    let bound = (2 * odd.len() as u32).saturating_sub(1);
    let mut q = 2 * ((p as u64 + i as u64) / (2 * i as u64)) as u32;
    while i <= bound {
        let right = bound.min(p / (q - 1));
        let log_q = small_logs[q as usize];
        let bias_pos = log_q.mod_neg(modulus);
        let bias_neg = bias_pos.mod_add(half, modulus);
        let neg_end = right.min(p / q);
        let mut r = p as i64 - q as i64 * i as i64;
        let step = 2 * q as i64;
        while i <= neg_end {
            odd[(i >> 1) as usize] = odd[(r as u32 >> 1) as usize].mod_add(bias_neg, modulus);
            i += 2;
            r -= step;
        }
        let mut r = -r;
        while i <= right {
            odd[(i >> 1) as usize] = odd[(r as u32 >> 1) as usize].mod_add(bias_pos, modulus);
            i += 2;
            r += step;
        }
        q -= 2;
    }
}

#[cfg(target_arch = "x86_64")]
mod farey_simd {
    use super::super::montgomery_simd;
    use super::{FareyTable, Unsigned};
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx2")]
    pub fn extend_odd_avx2(
        p: u32,
        modulus: u32,
        half: u32,
        mut i: u32,
        small_logs: &[u32],
        odd: &mut [u32],
    ) {
        let bound = (2 * odd.len() as u32).saturating_sub(1);
        let vmod = _mm256_set1_epi32(modulus as i32);
        let lanes0 = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
        let lanes1 = _mm256_setr_epi32(8, 9, 10, 11, 12, 13, 14, 15);
        let mut q = 2 * ((p as u64 + i as u64) / (2 * i as u64)) as u32;
        while i <= bound {
            let right = bound.min(p / (q - 1));
            let log_q = small_logs[q as usize];
            let bias_pos = log_q.mod_neg(modulus);
            let bias_neg = bias_pos.mod_add(half, modulus);
            if i + 30 > right {
                let mut r = q as i64 * i as i64 - p as i64;
                let step = 2 * q as i64;
                while i <= right {
                    let idx = (r.unsigned_abs() as u32 >> 1) as usize;
                    let bias = if r < 0 { bias_neg } else { bias_pos };
                    odd[(i >> 1) as usize] = odd[idx].mod_add(bias, modulus);
                    i += 2;
                    r += step;
                }
                q -= 2;
                continue;
            }
            let vq = _mm256_set1_epi32(q as i32);
            let vstep16 = _mm256_set1_epi32((16 * q) as i32);
            let off0 = _mm256_mullo_epi32(lanes0, vq);
            let off1 = _mm256_mullo_epi32(lanes1, vq);

            let neg_end = right.min(p / q);
            if i + 30 <= neg_end {
                let ptr = odd.as_mut_ptr();
                let vbias = _mm256_set1_epi32(bias_neg as i32);
                let base_idx = ((p as i64 - q as i64 * i as i64) >> 1) as i32;
                let mut vidx0 = _mm256_sub_epi32(_mm256_set1_epi32(base_idx), off0);
                let mut vidx1 = _mm256_sub_epi32(_mm256_set1_epi32(base_idx), off1);
                while i + 30 <= neg_end {
                    let pos = (i >> 1) as usize;
                    // SAFETY: for all 16 lanes, 0 <= vidx < pos and pos + 16 <= odd.len().
                    let (g0, g1) = unsafe {
                        (
                            _mm256_i32gather_epi32::<4>(ptr.cast(), vidx0),
                            _mm256_i32gather_epi32::<4>(ptr.cast(), vidx1),
                        )
                    };
                    let z0 = montgomery_simd::add_mod_256(g0, vbias, vmod);
                    let z1 = montgomery_simd::add_mod_256(g1, vbias, vmod);
                    // SAFETY: pos + 16 <= odd.len() because i + 30 <= neg_end <= bound.
                    unsafe {
                        _mm256_storeu_si256(ptr.add(pos).cast(), z0);
                        _mm256_storeu_si256(ptr.add(pos + 8).cast(), z1);
                    }
                    vidx0 = _mm256_sub_epi32(vidx0, vstep16);
                    vidx1 = _mm256_sub_epi32(vidx1, vstep16);
                    i += 32;
                }
            }
            let mut r = p as i64 - q as i64 * i as i64;
            let step = 2 * q as i64;
            while i <= neg_end {
                odd[(i >> 1) as usize] = odd[(r as u32 >> 1) as usize].mod_add(bias_neg, modulus);
                i += 2;
                r -= step;
            }

            let pos_simd_end = right.min(p.saturating_sub(30 * q + 1) / (q - 1));
            if i + 30 <= pos_simd_end {
                let ptr = odd.as_mut_ptr();
                let vbias = _mm256_set1_epi32(bias_pos as i32);
                let base_idx = ((q as i64 * i as i64 - p as i64) >> 1) as i32;
                let mut vidx0 = _mm256_add_epi32(_mm256_set1_epi32(base_idx), off0);
                let mut vidx1 = _mm256_add_epi32(_mm256_set1_epi32(base_idx), off1);
                while i + 30 <= pos_simd_end {
                    let pos = (i >> 1) as usize;
                    // SAFETY: for all 16 lanes, 0 <= vidx < pos and pos + 16 <= odd.len().
                    let (g0, g1) = unsafe {
                        (
                            _mm256_i32gather_epi32::<4>(ptr.cast(), vidx0),
                            _mm256_i32gather_epi32::<4>(ptr.cast(), vidx1),
                        )
                    };
                    let z0 = montgomery_simd::add_mod_256(g0, vbias, vmod);
                    let z1 = montgomery_simd::add_mod_256(g1, vbias, vmod);
                    // SAFETY: pos + 16 <= odd.len() because i + 30 <= pos_simd_end <= bound.
                    unsafe {
                        _mm256_storeu_si256(ptr.add(pos).cast(), z0);
                        _mm256_storeu_si256(ptr.add(pos + 8).cast(), z1);
                    }
                    vidx0 = _mm256_add_epi32(vidx0, vstep16);
                    vidx1 = _mm256_add_epi32(vidx1, vstep16);
                    i += 32;
                }
            }
            let mut r = q as i64 * i as i64 - p as i64;
            while i <= right {
                odd[(i >> 1) as usize] = odd[(r as u32 >> 1) as usize].mod_add(bias_pos, modulus);
                i += 2;
                r += step;
            }
            q -= 2;
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn answer_avx2(f: &FareyTable, values: &mut [u32]) {
        const CHUNK: usize = 1920;
        let desc = f.geom.desc.as_ptr();
        let logs = f.log_b.as_ptr();
        let odd = f.odd.as_ptr();
        let pow2_ptr = f.pow2.as_ptr();
        let vp = _mm256_set1_epi32(f.p as i32);
        let vh = _mm256_set1_epi32(f.half as i32);
        let vm = _mm256_set1_epi32(f.modulus as i32);
        let zero = _mm256_setzero_si256();
        let one = _mm256_set1_epi32(1);
        let seven = _mm256_set1_epi32(7);
        let low16 = _mm256_set1_epi32(0xffff);
        let exp_bias = _mm256_set1_epi32(126);
        let inverse = _mm256_set1_ps(f.inv);
        // SAFETY: f.pow2 has 24 u32 elements (>= 8).
        let powers = unsafe { _mm256_loadu_si256(pow2_ptr.cast()) };

        let mut desc_buf = [0u32; CHUNK];
        let mut idx_buf = [0u32; CHUNK];
        let mut bias_buf = [0u32; CHUNK];

        for chunk in values.chunks_mut(CHUNK) {
            let n = chunk.len();
            let limit = n & !15;
            let ptr = chunk.as_mut_ptr();

            let mut i = 0;
            while i < limit {
                // SAFETY: i + 16 <= limit <= chunk.len().
                let (x0, x1) = unsafe {
                    (
                        _mm256_loadu_si256(ptr.add(i).cast()),
                        _mm256_loadu_si256(ptr.add(i + 8).cast()),
                    )
                };
                // 0 < p < 2^31, so signed 0 < x < p rejects 0, >= p, and >= 2^31.
                let ok0 =
                    _mm256_and_si256(_mm256_cmpgt_epi32(x0, zero), _mm256_cmpgt_epi32(vp, x0));
                let ok1 =
                    _mm256_and_si256(_mm256_cmpgt_epi32(x1, zero), _mm256_cmpgt_epi32(vp, x1));
                if _mm256_movemask_epi8(_mm256_and_si256(ok0, ok1)) != -1 {
                    panic!("a must satisfy 1 <= a < p");
                }
                let sign0 = _mm256_cmpgt_epi32(x0, vh);
                let sign1 = _mm256_cmpgt_epi32(x1, vh);
                let y0 = _mm256_blendv_epi8(x0, _mm256_sub_epi32(vp, x0), sign0);
                let y1 = _mm256_blendv_epi8(x1, _mm256_sub_epi32(vp, x1), sign1);
                let idx0 = _mm256_cvtps_epi32(_mm256_mul_ps(_mm256_cvtepi32_ps(y0), inverse));
                let idx1 = _mm256_cvtps_epi32(_mm256_mul_ps(_mm256_cvtepi32_ps(y1), inverse));
                // SAFETY: y <= half implies idx <= 1 << (bits - 1) < desc.len(); i + 16 <= CHUNK.
                unsafe {
                    let z0 = _mm256_i32gather_epi32::<4>(desc.cast(), idx0);
                    let z1 = _mm256_i32gather_epi32::<4>(desc.cast(), idx1);
                    _mm256_storeu_si256(desc_buf.as_mut_ptr().add(i).cast(), z0);
                    _mm256_storeu_si256(desc_buf.as_mut_ptr().add(i + 8).cast(), z1);
                }
                i += 16;
            }

            let mut i = 0;
            while i < limit {
                for j in 0..2 {
                    let off = i + 8 * j;
                    // SAFETY: off + 8 <= limit <= chunk.len() <= CHUNK.
                    let (x, z) = unsafe {
                        (
                            _mm256_loadu_si256(ptr.add(off).cast()),
                            _mm256_loadu_si256(desc_buf.as_ptr().add(off).cast()),
                        )
                    };
                    let mut sign = _mm256_cmpgt_epi32(x, vh);
                    let y = _mm256_blendv_epi8(x, _mm256_sub_epi32(vp, x), sign);
                    let b = _mm256_and_si256(z, low16);
                    let c = _mm256_srli_epi32::<16>(z);
                    let r = _mm256_sub_epi32(_mm256_mullo_epi32(y, b), _mm256_mullo_epi32(vp, c));
                    // SAFETY: b <= geom.order < log_b.len().
                    let lb = unsafe { _mm256_i32gather_epi32::<4>(logs.cast(), b) };
                    sign = _mm256_xor_si256(sign, _mm256_srai_epi32::<31>(r));
                    let a = _mm256_abs_epi32(r);
                    let bit = _mm256_and_si256(a, _mm256_sub_epi32(zero, a));
                    let t = _mm256_sub_epi32(
                        _mm256_srli_epi32::<23>(_mm256_castps_si256(_mm256_cvtepi32_ps(bit))),
                        exp_bias,
                    );
                    let idx = _mm256_srlv_epi32(a, t);
                    let exponent = _mm256_sub_epi32(t, one);
                    let mut corr = _mm256_permutevar8x32_epi32(powers, exponent);
                    let large = _mm256_cmpgt_epi32(exponent, seven);
                    if _mm256_movemask_epi8(large) != 0 {
                        // SAFETY: r != 0 (prime p) and |r| <= bound < 2^24, so exponent < 24.
                        corr = unsafe {
                            _mm256_mask_i32gather_epi32::<4>(corr, pow2_ptr.cast(), exponent, large)
                        };
                    }
                    let diff = montgomery_simd::sub_mod_256(corr, lb, vm);
                    let bias = montgomery_simd::add_mod_256(diff, _mm256_and_si256(sign, vh), vm);
                    // SAFETY: off + 8 <= limit <= CHUNK.
                    unsafe {
                        _mm256_storeu_si256(idx_buf.as_mut_ptr().add(off).cast(), idx);
                        _mm256_storeu_si256(bias_buf.as_mut_ptr().add(off).cast(), bias);
                    }
                }
                i += 16;
            }

            let mut i = 0;
            while i < limit {
                // SAFETY: i + 16 <= limit <= chunk.len() <= CHUNK and every idx < odd.len().
                let (a0, a1, b0, b1) = unsafe {
                    let idx0 = _mm256_loadu_si256(idx_buf.as_ptr().add(i).cast());
                    let idx1 = _mm256_loadu_si256(idx_buf.as_ptr().add(i + 8).cast());
                    (
                        _mm256_i32gather_epi32::<4>(odd.cast(), idx0),
                        _mm256_i32gather_epi32::<4>(odd.cast(), idx1),
                        _mm256_loadu_si256(bias_buf.as_ptr().add(i).cast()),
                        _mm256_loadu_si256(bias_buf.as_ptr().add(i + 8).cast()),
                    )
                };
                let a0 = montgomery_simd::add_mod_256(a0, b0, vm);
                let a1 = montgomery_simd::add_mod_256(a1, b1, vm);
                // SAFETY: i + 16 <= limit <= chunk.len().
                unsafe {
                    _mm256_storeu_si256(ptr.add(i).cast(), a0);
                    _mm256_storeu_si256(ptr.add(i + 8).cast(), a1);
                }
                i += 16;
            }

            for v in &mut chunk[limit..] {
                assert!((1..f.p).contains(v), "a must satisfy 1 <= a < p");
                *v = f.log_scalar(*v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{math::primitive_root, tools::Xorshift};

    fn check_solver(p: u32, g: u32, queries: &[u32], solver: &PrimeDiscreteLogarithm) {
        let batch = solver.log_batch(queries.iter().copied());
        assert_eq!(batch.len(), queries.len());
        for (&a, &bx) in queries.iter().zip(&batch) {
            let sx = solver.log(a);
            assert_eq!(sx, bx, "log vs log_batch mismatch: p={p} g={g} a={a}");
            assert!(sx < p - 1, "exponent out of range: p={p} x={sx}");
            assert_eq!(
                mod_pow(u64::from(g), u64::from(sx), u64::from(p)) as u32,
                a,
                "invalid dlog: p={p} g={g} a={a} x={sx}"
            );
        }
    }

    fn build_queries(p: u32, g: u32, count: usize, rng: &mut Xorshift) -> Vec<u32> {
        let half = (p - 1) / 2;
        let mut queries = vec![1, g, p - 1];
        if half >= 1 {
            queries.push(half);
        }
        if half + 1 < p {
            queries.push(half + 1);
        }
        for shift in 0..21 {
            let v = 1u32 << shift;
            if v < p {
                queries.push(v);
                queries.push(p - v);
            }
        }
        let s = p.isqrt();
        for d in [s.saturating_sub(1), s, s + 1, s + 2] {
            if d >= 1 && d < p {
                queries.push(d);
                queries.push(p - d);
            }
        }
        while queries.len() < count {
            queries.push(rng.random(1..p));
        }
        queries.truncate(count);
        queries
    }

    #[test]
    fn test_prime_discrete_logarithm_small_primes() {
        let pl = PrimeList::new(100);
        for p in pl.primes() {
            let g = primitive_root(u64::from(p)) as u32;
            let queries: Vec<u32> = (1..p).collect();
            for hint in [0, p as usize] {
                check_solver(p, g, &queries, &PrimeDiscreteLogarithm::new(p, g, hint));
            }
        }
    }

    #[test]
    fn test_prime_discrete_logarithm_strategies_and_boundaries() {
        let mut rng = Xorshift::default();
        let cases = [
            (2_039, 10),
            (2_039, 1_000),
            (2_053, 10),
            (2_053, 1_000),
            (65_521, 1_000),
            (65_521, 20_000),
            (65_537, 1_000),
            (65_537, 100_000),
            (1_003_963, 100_000),
            (16_777_213, 100_000),
            (16_777_259, 100_000),
            (998_244_353, 100_000),
            (1_000_000_007, 1_000),
            (2_147_483_647, 1),
            (2_147_483_647, 100_000),
        ];
        for &(p, hint) in &cases {
            let g = primitive_root(u64::from(p)) as u32;
            let queries = build_queries(p, g, hint.max(256), &mut rng);
            let solver = PrimeDiscreteLogarithm::new(p, g, hint);
            check_solver(p, g, &queries, &solver);
        }
    }

    #[test]
    fn test_prime_discrete_logarithm_batch_lengths() {
        let mut rng = Xorshift::default();
        for p in [65_537u32, 16_777_259u32, 998_244_353u32] {
            let g = primitive_root(u64::from(p)) as u32;
            let solver = PrimeDiscreteLogarithm::new(p, g, 100_000);
            for len in [
                0, 1, 7, 8, 9, 15, 16, 17, 31, 32, 33, 1919, 1920, 1921, 3845,
            ] {
                let queries = build_queries(p, g, len, &mut rng);
                check_solver(p, g, &queries, &solver);
            }
        }
    }
}
