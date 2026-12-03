use super::partial_fft::with_roots;
use super::{Complex, ConvolveSteps, U64Convolve, Zero};
#[cfg(target_arch = "x86_64")]
use super::{SimdBackend, advise_huge_pages, simd_backend};

pub enum ConvolveRealFft {}

#[cfg(target_arch = "x86_64")]
pub mod simd {
    use super::{advise_huge_pages, with_roots};
    macro_rules! packed_product {
        ($name:ident, $isa:ident, $block:ident, $lanes:literal, $feature:literal) => {
            #[target_feature(enable = $feature)]
            fn $name<T>(
                a: impl ExactSizeIterator<Item = f64>,
                b: impl ExactSizeIterator<Item = f64>,
                range: std::ops::Range<usize>,
                convert: impl Fn(f64) -> T,
            ) -> Vec<T> {
                use super::super::partial_fft::{eval_twiddle, $isa::*};
                fn pack(input: impl Iterator<Item = f64>, n: usize) -> Vec<$block> {
                    let mut blocks = Vec::with_capacity(n / $lanes);
                    advise_huge_pages(&mut blocks);
                    blocks.resize(n / $lanes, $block::default());
                    for (i, x) in input.enumerate() {
                        if i < n {
                            blocks[i / $lanes].re[i % $lanes] = x;
                        } else {
                            blocks[(i - n) / $lanes].im[i % $lanes] = x;
                        }
                    }
                    blocks
                }
                let n = (range.end.next_power_of_two() / 2).max($lanes);
                let mut a = pack(a, n);
                let mut b = pack(b, n);
                fft_soa(&mut a);
                fft_soa(&mut b);
                let count = a.len();
                with_roots(2 * count, |cache| {
                    for (i, (x, y)) in a.iter_mut().zip(b).enumerate() {
                        let w = eval_twiddle(cache, 1, count, i);
                        let (mut br, mut bi) = load(&y);
                        let (mut re, mut im) = (splat(0.), splat(0.));
                        for j in 0..$lanes {
                            multiply_accumulate(
                                &mut re,
                                &mut im,
                                splat(x.re[j]),
                                splat(x.im[j]),
                                br,
                                bi,
                            );
                            if j + 1 < $lanes {
                                (br, bi) = complex_mul(
                                    rotate(br),
                                    rotate(bi),
                                    first(w.re, 1.),
                                    first(w.im, 0.),
                                );
                            }
                        }
                        store(x, re, im);
                    }
                });
                ifft_soa(&mut a);
                range
                    .map(|i| {
                        if i < n {
                            a[i / $lanes].re[i % $lanes]
                        } else {
                            a[(i - n) / $lanes].im[i % $lanes]
                        }
                    })
                    .map(convert)
                    .collect()
            }
        };
    }
    packed_product!(product_four, avx2, Complex4, 4, "avx2,fma");
    packed_product!(product_eight, avx512, Complex8, 8, "avx2,fma,avx512f");

    #[target_feature(enable = "avx2,fma")]
    pub fn convolve_f64<T>(
        a: impl ExactSizeIterator<Item = f64>,
        b: impl ExactSizeIterator<Item = f64>,
        range: std::ops::Range<usize>,
        convert: impl Fn(f64) -> T,
    ) -> Vec<T> {
        if is_x86_feature_detected!("avx512f") {
            return unsafe { product_eight(a, b, range, convert) };
        }
        product_four(a, b, range, convert)
    }
    #[target_feature(enable = "avx2")]
    pub fn convolve_i64_avx2(a: &[i64], b: &[i64], len: usize) -> Vec<i64> {
        super::convolve_i64_naive(a, b, len)
    }
    #[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
    pub fn convolve_i64_avx512(a: &[i64], b: &[i64], len: usize) -> Vec<i64> {
        super::convolve_i64_naive(a, b, len)
    }
}

fn bit_reverse<T>(f: &mut [T]) {
    let mut ip = vec![0u32];
    let mut k = f.len();
    let mut m = 1;
    while 2 * m < k {
        k /= 2;
        for j in 0..m {
            ip.push(ip[j] + k as u32);
        }
        m *= 2;
    }
    if m == k {
        for i in 1..m {
            for j in 0..i {
                let ji = j + ip[i] as usize;
                let ij = i + ip[j] as usize;
                f.swap(ji, ij);
            }
        }
    } else {
        for i in 1..m {
            for j in 0..i {
                let ji = j + ip[i] as usize;
                let ij = i + ip[j] as usize;
                f.swap(ji, ij);
                f.swap(ji + m, ij + m);
            }
        }
    }
}

fn real_twiddles(n: usize, inverse: bool, mut f: impl FnMut(usize, Complex<f64>)) {
    const BLOCK: usize = 256;
    let sign = if inverse { 1.0 } else { -1.0 };
    let step = Complex::primitive_nth_root_of_unity(sign * n as f64);
    for start in (1..n / 4).step_by(BLOCK) {
        let mut w = Complex::polar(1.0, sign * std::f64::consts::TAU * start as f64 / n as f64);
        for k in start..(start + BLOCK).min(n / 4) {
            f(k, w);
            w *= step;
        }
    }
}

pub fn transform_real(t: impl IntoIterator<Item = f64>, len: usize) -> Vec<Complex<f64>> {
    let n = len.max(4).next_power_of_two();
    let mut f = vec![Complex::zero(); n / 2];
    for (i, t) in t.into_iter().enumerate() {
        if i & 1 == 0 {
            f[i / 2].re = t;
        } else {
            f[i / 2].im = t;
        }
    }
    fft(&mut f);
    bit_reverse(&mut f);
    f[0] = Complex::new(f[0].re + f[0].im, f[0].re - f[0].im);
    f[n / 4] = f[n / 4].conjugate();
    real_twiddles(n, false, |k, wk| {
        let c = wk.conjugate().transpose() + 1.;
        let d = c * (f[k] - f[n / 2 - k].conjugate()) * 0.5;
        f[k] -= d;
        f[n / 2 - k] += d.conjugate();
    });
    f
}

pub fn inverse_transform_real(mut f: Vec<Complex<f64>>, len: usize) -> Vec<f64> {
    let n = len.max(4).next_power_of_two();
    assert_eq!(f.len(), n / 2);
    f[0] = Complex::new((f[0].re + f[0].im) * 0.5, (f[0].re - f[0].im) * 0.5);
    f[n / 4] = f[n / 4].conjugate();
    real_twiddles(n, true, |k, wk| {
        let c = wk.transpose().conjugate() + 1.;
        let d = c * (f[k] - f[n / 2 - k].conjugate()) * 0.5;
        f[k] -= d;
        f[n / 2 - k] += d.conjugate();
    });
    bit_reverse(&mut f);
    ifft(&mut f);
    let inv = 1. / (n / 2) as f64;
    (0..len)
        .map(|i| inv * if i & 1 == 0 { f[i / 2].re } else { f[i / 2].im })
        .collect()
}

#[inline(always)]
fn convolve_i64_naive(a: &[i64], b: &[i64], len: usize) -> Vec<i64> {
    let (a, b) = if a.len() < b.len() { (b, a) } else { (a, b) };
    if b.len() == 1 {
        return a.iter().map(|a| a.wrapping_mul(b[0])).collect();
    }
    let mut c = vec![0i64; len];
    for (i, a) in a.chunks(1024).enumerate() {
        for (j, b) in b.iter().enumerate() {
            let start = i * 1024 + j;
            for (c, a) in c[start..start + a.len()].iter_mut().zip(a) {
                *c = c.wrapping_add(a.wrapping_mul(*b));
            }
        }
    }
    c
}

/// Signed coefficients are computed modulo 2^64.
impl ConvolveSteps for ConvolveRealFft {
    type T = Vec<i64>;
    /// Unpadded coefficients and their cyclic period, `len.max(4).next_power_of_two()`.
    type F = (Vec<i64>, usize);
    fn length(t: &Self::T) -> usize {
        t.len()
    }
    fn transform(t: Self::T, len: usize) -> Self::F {
        let period = len.max(4).next_power_of_two();
        assert!(t.len() <= period);
        (t, period)
    }
    fn inverse_transform((mut t, period): Self::F, len: usize) -> Self::T {
        assert_eq!(period, len.max(4).next_power_of_two());
        t.resize(len, 0);
        t
    }
    fn convolve(a: Self::T, b: Self::T) -> Self::T {
        signed_product(&a, &b, None)
    }
    fn multiply(f: &mut Self::F, g: &Self::F) {
        assert_eq!(f.1, g.1);
        f.0 = signed_product(&f.0, &g.0, Some(f.1));
    }
    fn square(t: Self::T, len: usize) -> Self::T {
        let (t, period) = Self::transform(t, len);
        Self::inverse_transform((signed_product(&t, &t, Some(period)), period), len)
    }
}

fn signed_product(a: &[i64], b: &[i64], period: Option<usize>) -> Vec<i64> {
    let len = (a.len() + b.len()).saturating_sub(1);
    let period = period.unwrap_or(len);
    let mut result = if a.len().min(b.len()) <= 64 {
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { simd::convolve_i64_avx512(a, b, len) },
            unsafe { simd::convolve_i64_avx2(a, b, len) },
            convolve_i64_naive(a, b, len)
        )
    } else {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            let max_abs = |v: &[i64]| v.iter().map(|x| x.unsigned_abs()).max().unwrap() as u128;
            let log = len.next_power_of_two().ilog2();
            // The FFT error is at most gamma_(80*log) * ||a||₂ * ||b||₂.
            // sqrt(a.len()*b.len()) <= (len+1)/2 makes this bound less than 0.236.
            let limit = ((3u64 << 44) >> log) / u64::from(log);
            if max_abs(a) * max_abs(b) <= u128::from(limit) {
                if period < len {
                    return cyclic_fft(a, b, period);
                }
                return unsafe {
                    simd::convolve_f64(
                        a.iter().map(|&x| x as f64),
                        b.iter().map(|&x| x as f64),
                        0..len,
                        round_coefficient,
                    )
                };
            }
        }
        let unsigned = |v: &[i64]| v.iter().map(|&x| x as u64).collect();
        U64Convolve::convolve(unsigned(a), unsigned(b))
            .into_iter()
            .map(|x| x as i64)
            .collect()
    };
    if result.len() > period {
        let (low, high) = result.split_at_mut(period);
        for (x, &mut y) in low.iter_mut().zip(high) {
            *x = x.wrapping_add(y);
        }
        result.truncate(period);
    }
    result
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn round_coefficient(x: f64) -> i64 {
    // The magnitude is below 2^42. At this bias the spacing is one.
    const BIAS: f64 = (3u64 << 51) as f64;
    (x + BIAS).to_bits() as i64 - BIAS.to_bits() as i64
}

#[cfg(target_arch = "x86_64")]
fn cyclic_fft(a: &[i64], b: &[i64], period: usize) -> Vec<i64> {
    let n = period / 2;
    let transform = |v: &[i64]| {
        let (pairs, last) = v.as_chunks::<2>();
        let mut z = Vec::with_capacity(n);
        advise_huge_pages(&mut z);
        z.extend(pairs.iter().map(|&[e, o]| Complex::new(e as f64, o as f64)));
        if let [e] = last {
            z.push(Complex::new(*e as f64, 0.));
        }
        z.resize(n, Complex::zero());
        fft(&mut z);
        z
    };
    let mut x = transform(a);
    let y = transform(b);
    with_roots(n / 2, |roots| {
        let (a, b) = (x[0], y[0]);
        x[0] = Complex::new(a.re * b.re + a.im * b.im, a.re * b.im + a.im * b.re);
        x[1] *= y[1];
        // Pack even and odd coefficients as E+iO. Their product needs (1+w)Oa*Ob
        // added to the complex product. Opposite frequencies share conjugate corrections.
        for level in 1..n.ilog2() {
            let h = 1 << level;
            let (low, high) = x[h..2 * h].split_at_mut(h / 2);
            for (i, (l, r)) in low.iter_mut().zip(high.iter_mut().rev()).enumerate() {
                let j = h + i;
                let (yl, yr) = (y[j], y[2 * h - 1 - i]);
                let w = roots[j / 2];
                let w = if j & 1 == 0 { w } else { -w };
                let d = (*l - r.conjugate()) * (yl - yr.conjugate()) * (w + 1.) * -0.25;
                *l = *l * yl + d;
                *r = *r * yr + d.conjugate();
            }
        }
    });
    ifft(&mut x);
    let scale = 1. / n as f64;
    x.into_iter()
        .flat_map(|z| [z.re, z.im])
        .map(|v| round_coefficient(v * scale))
        .collect()
}

fn middle_product_f64_scalar(
    a: impl ExactSizeIterator<Item = f64>,
    b: impl ExactSizeIterator<Item = f64>,
) -> Vec<f64> {
    let a_len = a.len();
    let b_len = b.len();
    let len = a_len + b_len - 1;
    let mut a = transform_real(a, len);
    let b = transform_real(b, len);
    a[0].re *= b[0].re;
    a[0].im *= b[0].im;
    for (x, y) in a[1..].iter_mut().zip(&b[1..]) {
        *x *= *y;
    }
    inverse_transform_real(a, len)[b_len - 1..a_len].to_vec()
}

impl ConvolveRealFft {
    /// Returns coefficients `b.len() - 1..a.len()` of the convolution of `a` and `b`.
    /// Panics unless `0 < b.len() <= a.len()`.
    pub fn middle_product_f64(
        a: impl ExactSizeIterator<Item = f64>,
        b: impl ExactSizeIterator<Item = f64>,
    ) -> Vec<f64> {
        assert!(0 < b.len() && b.len() <= a.len());
        crate::avx_helper!(@dispatch_avx2_fma return unsafe {
            let range = b.len() - 1..a.len();
            simd::convolve_f64(a, b, range, |x| x)
        }, ());
        middle_product_f64_scalar(a, b)
    }
}

macro_rules! fft_kernel {
    ($a:expr, $cache:expr, $inverse:expr, $offset:expr, $bottom:expr, $top:expr) => {{
        let (offset, bottom, top) = ($offset, $bottom, $top);
        let a = $a;
        let cache = $cache;
        let n = a.len();
        if $inverse {
            let mut v = bottom;
            if v == 1 && n.trailing_zeros() & 1 == 1 {
                for (a, w) in a
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(&cache[offset / 2..])
                {
                    let y = (a[0] - a[1]) * w.conjugate();
                    a[0] += a[1];
                    a[1] = y;
                }
                v = 2;
            }
            while v < top {
                for (q, block) in a.chunks_exact_mut(v * 4).enumerate() {
                    let (a, rest) = block.split_at_mut(v);
                    let (b, rest) = rest.split_at_mut(v);
                    let (c, d) = rest.split_at_mut(v);
                    let q = offset / (4 * v) + q;
                    let w0 = cache[q].conjugate();
                    let w1 = cache[q << 1].conjugate();
                    let w3 = w0 * w1;
                    for (((a, b), c), d) in a.iter_mut().zip(b).zip(c).zip(d) {
                        let ac0 = *a + *b;
                        let ac1 = *c + *d;
                        let bd0 = *a - *b;
                        let bd1 = *c - *d;
                        let bd1 = Complex::new(-bd1.im, bd1.re);
                        *a = ac0 + ac1;
                        *b = (bd0 + bd1) * w1;
                        *c = (ac0 - ac1) * w0;
                        *d = (bd0 - bd1) * w3;
                    }
                }
                v <<= 2;
            }
        } else {
            let mut v = top / 2;
            while v >= 2 * bottom {
                let l = v / 2;
                for (q, block) in a.chunks_exact_mut(l * 4).enumerate() {
                    let (a, rest) = block.split_at_mut(l);
                    let (b, rest) = rest.split_at_mut(l);
                    let (c, d) = rest.split_at_mut(l);
                    let q = offset / (4 * l) + q;
                    let w0 = cache[q];
                    let w1 = cache[q << 1];
                    let w3 = w0 * w1;
                    for (((a, b), c), d) in a.iter_mut().zip(b).zip(c).zip(d) {
                        let bv = *b * w1;
                        let cv = *c * w0;
                        let dv = *d * w3;
                        let ac0 = *a + cv;
                        let ac1 = *a - cv;
                        let bd0 = bv + dv;
                        let bd1 = bv - dv;
                        let bd1 = Complex::new(bd1.im, -bd1.re);
                        *a = ac0 + bd0;
                        *b = ac0 - bd0;
                        *c = ac1 + bd1;
                        *d = ac1 - bd1;
                    }
                }
                v >>= 2;
            }
            if bottom == 1 && v == 1 {
                for (a, w) in a
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(&cache[offset / 2..])
                {
                    let y = a[1] * *w;
                    a[1] = a[0] - y;
                    a[0] += y;
                }
            }
        }
    }};
}

pub fn fft(a: &mut [Complex<f64>]) {
    fft_dispatch::<false>(a);
}

pub fn ifft(a: &mut [Complex<f64>]) {
    fft_dispatch::<true>(a);
}

fn fft_dispatch<const INVERSE: bool>(a: &mut [Complex<f64>]) {
    with_roots(a.len() / 2, |cache| {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            return unsafe { fft_avx2::<INVERSE>(a, cache) };
        }
        fft_kernel!(a, cache, INVERSE, 0, 1, a.len());
    });
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn fft_avx2<const INVERSE: bool>(a: &mut [Complex<f64>], cache: &[Complex<f64>]) {
    let n = a.len();
    let log = n.ilog2();
    // Removing an even number of levels leaves the radix-2 stage inside each tile.
    let tile = 1 << (log - 2 * (log / 4));
    if !INVERSE {
        fft_kernel!(&mut *a, cache, false, 0, tile, n);
    }
    for (i, block) in a.chunks_exact_mut(tile).enumerate() {
        fft_kernel!(block, cache, INVERSE, i * tile, 1, tile);
    }
    if INVERSE {
        fft_kernel!(a, cache, true, 0, tile, n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rand, tools::Xorshift};

    #[test]
    fn test_fft() {
        let mut rng = Xorshift::default();
        for log_n in 1..=16 {
            let n = 1 << log_n;
            let input: Vec<_> = (0..n)
                .map(|_| {
                    Complex::new(
                        (rng.randf() - 0.5) * 200_000.,
                        (rng.randf() - 0.5) * 200_000.,
                    )
                })
                .collect();
            let mut actual = input.clone();
            fft(&mut actual);
            if n <= 64 {
                for k in 0..n {
                    let mut expected: Complex<f64> = Complex::zero();
                    for (j, value) in input.iter().enumerate() {
                        let angle = -std::f64::consts::TAU * (j * k) as f64 / n as f64;
                        expected += *value * Complex::new(angle.cos(), angle.sin());
                    }
                    let actual = actual[k.reverse_bits() >> (usize::BITS - log_n)];
                    assert!((actual.re - expected.re).abs() < 1e-6);
                    assert!((actual.im - expected.im).abs() < 1e-6);
                }
            }
            ifft(&mut actual);
            for (actual, expected) in actual.into_iter().zip(input) {
                assert!((actual.re / n as f64 - expected.re).abs() < 1e-7);
                assert!((actual.im / n as f64 - expected.im).abs() < 1e-7);
            }
        }
    }

    #[test]
    fn test_convolve_fft() {
        let mut rng = Xorshift::default();
        for size in [64usize, 1024] {
            for n in size - 1..=size + 1 {
                let m = size + 1;
                let a: Vec<i64> = rng.random_iter(-128..=128).take(n).collect();
                let factor = rng.random(1i64..=256) * if rng.gen_bool(0.5) { 1 } else { -1 };
                let b: Vec<_> = (0..m)
                    .map(|i| if i & 1 == 0 { factor } else { -factor })
                    .collect();
                let mut prefix = vec![0; n + 1];
                for (i, value) in a.iter().enumerate() {
                    prefix[i + 1] = prefix[i] + if i & 1 == 0 { *value } else { -*value };
                }
                let expected: Vec<_> = (0..n + m - 1)
                    .map(|i| {
                        (prefix[(i + 1).min(n)] - prefix[(i + 1).saturating_sub(m)])
                            * if i & 1 == 0 { factor } else { -factor }
                    })
                    .collect();
                assert_eq!(ConvolveRealFft::convolve(a.clone(), b.clone()), expected);
                assert_eq!(ConvolveRealFft::convolve(b, a), expected);
            }
        }
        for m in 1..=32 {
            for n in [
                rng.random(1..=64),
                1023,
                1024,
                1025,
                rng.random(1026..=3073),
            ] {
                let factor = rng.random(1i64..=16);
                let limit = (1i64 << 53) / m as i64 / factor;
                let a: Vec<_> = (0..n)
                    .map(|_| {
                        (limit - rng.random(0i64..=128)) * if rng.gen_bool(0.5) { 1 } else { -1 }
                    })
                    .collect();
                let b: Vec<i64> = rng.random_iter(-factor..=factor).take(m).collect();
                let mut expected = vec![0; n + m - 1];
                for (i, a) in a.iter().enumerate() {
                    for (j, b) in b.iter().enumerate() {
                        expected[i + j] += a * b;
                    }
                }
                assert_eq!(ConvolveRealFft::convolve(a.clone(), b.clone()), expected);
                assert_eq!(ConvolveRealFft::convolve(b, a), expected);
            }
        }
        for n in 0..10 {
            for m in 0..10 {
                for rn in 0..2 {
                    for rm in 0..2 {
                        let n = 2usize.pow(n);
                        let m = 2usize.pow(m);
                        let n = n - rng.random(0..n) * rn;
                        let m = m - rng.random(0..m) * rm;
                        const A: i64 = 100_000;
                        rand!(rng, a: [-A..=A; n], b: [-A..=A; m]);
                        let mut c = vec![0; n + m - 1];
                        for i in 0..n {
                            for j in 0..m {
                                c[i + j] += a[i] * b[j];
                            }
                        }
                        let d = ConvolveRealFft::convolve(a, b);
                        assert_eq!(c, d);
                    }
                }
            }
        }
    }

    #[test]
    fn test_signed_product() {
        let limit = (3i64 << 44) / (256 * 8);
        for magnitude in [limit - 1, limit, limit + 1, (1 << 53) + 1, i64::MAX] {
            let a = vec![magnitude; 65];
            let b: Vec<_> = (0..66).map(|i| if i % 2 == 0 { 1 } else { -1 }).collect();
            let mut expected = vec![0i128; 130];
            for (i, &x) in a.iter().enumerate() {
                for (j, &y) in b.iter().enumerate() {
                    expected[i + j] += i128::from(x) * i128::from(y);
                }
            }
            let expected: Vec<_> = expected
                .into_iter()
                .map(|x| i64::try_from(x).unwrap())
                .collect();
            assert_eq!(ConvolveRealFft::convolve(a, b), expected);
        }
        let m = i64::MAX;
        assert_eq!(
            ConvolveRealFft::convolve(vec![m; 3], vec![1, -1, -1, 1]),
            [m, 0, -m, -m, 0, m]
        );
        assert_eq!(
            ConvolveRealFft::convolve(vec![m; 3], vec![1, -2, 1]),
            [m, -m, 0, -m, m]
        );
    }

    #[test]
    fn test_cyclic_steps() {
        let a = vec![i64::MIN, (1 << 53) + 1, i64::MAX, -1];
        let mut f = ConvolveRealFft::transform(a.clone(), 3);
        let shift = ConvolveRealFft::transform(vec![0, 1], 4);
        assert_eq!(ConvolveRealFft::inverse_transform(f.clone(), 4), a);
        ConvolveRealFft::multiply(&mut f, &shift);
        ConvolveRealFft::multiply(&mut f, &shift);
        assert_eq!(ConvolveRealFft::inverse_transform(f, 3), [a[2], a[3], a[0]]);
        let a = vec![1, -(1 << 31), 2, 1];
        let middle = 1i64 << 31;
        assert_eq!(
            ConvolveRealFft::square(a, 3),
            [5 - 2 * middle, 4 - 2 * middle, middle * middle + 5]
        );
        let mut rng = Xorshift::default();
        let period = 128;
        let a: Vec<i64> = rng.random_iter(-23..=23).take(97).collect();
        let b: Vec<i64> = rng.random_iter(-19..=19).take(72).collect();
        let mut product = vec![0i128; period];
        for (i, &a) in a.iter().enumerate() {
            for (j, &b) in b.iter().enumerate() {
                product[(i + j) % period] += i128::from(a) * i128::from(b);
            }
        }
        let mut f = ConvolveRealFft::transform(a, period);
        ConvolveRealFft::multiply(&mut f, &ConvolveRealFft::transform(b, period));
        let result = ConvolveRealFft::inverse_transform(f, period);
        assert!(result.into_iter().map(i128::from).eq(product));
    }
}
