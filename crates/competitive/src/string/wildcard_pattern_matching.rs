use super::{advise_huge_pages, partial_fft};

/// Matches bytes with `?` as a wildcard on either side.
/// Requires round-to-nearest binary64 arithmetic with gradual underflow and no fast-math.
pub fn wildcard_pattern_matching(p: &[u8], s: &[u8]) -> Vec<bool> {
    assert!(!p.is_empty());
    assert!(p.len() <= s.len());
    matching_with_limit(p, s, FFT_LIMIT)
}

// The score is sum(mask_s * mask_p * (s - p)^2), an integer >= 1 on a mismatch.
// For n,m <= 2^22, 65536 * gamma_3295 * sqrt(n*m) + 2^-900 < 0.100556.
// This includes root-table generation, partial transforms and leaf products.
// Scores from separate tiles or pattern pieces are never added in floating point.
const FFT_LIMIT: usize = 1 << 22;

fn matching_with_limit(p: &[u8], s: &[u8], limit: usize) -> Vec<bool> {
    if s.len() <= limit {
        if let Some(result) = near_power_of_two(p, s) {
            return result;
        }
        return bounded(p, s, |value| value.abs() < 0.5);
    }
    let mut result = vec![true; s.len() - p.len() + 1];
    for offset in (0..p.len()).step_by(limit / 2) {
        let part = &p[offset..offset + (p.len() - offset).min(limit / 2)];
        let step = limit - part.len() + 1;
        for start in (0..result.len()).step_by(step) {
            let count = step.min(result.len() - start);
            let text = &s[start + offset..start + offset + count + part.len() - 1];
            let values = bounded(part, text, |value| value.abs() < 0.5);
            for (answer, value) in result[start..start + count].iter_mut().zip(values) {
                *answer &= value;
            }
        }
    }
    result
}

fn near_power_of_two(p: &[u8], s: &[u8]) -> Option<Vec<bool>> {
    let width = s.len().next_power_of_two() / 2;
    let overhang = s.len() - width;
    let outputs = s.len() - p.len() + 1;
    if width < 64 || overhang.saturating_mul(p.len().min(outputs)) > 8 * width {
        return None;
    }

    // Split the larger dimension so the first part of the correlation fits in width.
    if p.len() <= outputs {
        let mut result = bounded(p, &s[..width], |value| value.abs() < 0.5);
        result.extend(direct_matches(p, &s[width - p.len() + 1..]));
        Some(result)
    } else {
        let split = width - outputs + 1;
        let mut result = bounded(&p[..split], &s[..width], |value| value.abs() < 0.5);
        for (answer, tail) in result
            .iter_mut()
            .zip(direct_matches(&p[split..], &s[split..]))
        {
            *answer &= tail;
        }
        Some(result)
    }
}

fn direct_matches<'a>(p: &'a [u8], s: &'a [u8]) -> impl Iterator<Item = bool> + 'a {
    let (blocks, rest) = p.as_chunks::<32>();
    s.windows(p.len()).map(move |window| {
        let (text, tail) = window.as_chunks::<32>();
        blocks.iter().zip(text).all(|(a, b)| {
            let mut mismatch = false;
            for (&a, &b) in a.iter().zip(b) {
                mismatch |= (a != b) & (a != b'?') & (b != b'?');
            }
            !mismatch
        }) && rest
            .iter()
            .zip(tail)
            .all(|(&a, &b)| a == b || a == b'?' || b == b'?')
    })
}

fn bounded<T>(p: &[u8], s: &[u8], convert: impl FnMut(f64) -> T) -> Vec<T> {
    crate::avx_helper!(@dispatch_avx2_fma unsafe { avx2::run(p, s, convert) }, scalar::run(p, s, convert))
}

fn capacity<T>(len: usize) -> Vec<T> {
    let mut result = Vec::with_capacity(len);
    advise_huge_pages(&mut result);
    result
}

macro_rules! matching_kernel {
    ($($attr:meta),*) => {
        $(#[$attr])*
        pub fn run<T>(
            p: &[u8],
            s: &[u8],
            mut convert: impl FnMut(f64) -> T,
        ) -> Vec<T> {
            const LANES: usize = 4;
            let n = s.len().next_power_of_two().max(2 * LANES) / 2;
            let blocks = n / LANES;
            let mut pattern: Vec<Complex4> = capacity(blocks);
            let mut text: Vec<Complex4> = capacity(blocks);
            let mut product: Vec<Complex4> = capacity(blocks);
            product.resize(blocks, Complex4::default());
            // Reuse both transform buffers after adding each term to the product.
            for term in 0..3 {
                macro_rules! pack_term {
                    ($buffer:ident, $src:ident, $reverse:literal, $coefficient:expr) => {{
                        $buffer.clear();
                        let split = $src.len().min(n);
                        let (lo, hi) = if $reverse {
                            let (hi, lo) = $src.split_at($src.len() - split);
                            (lo, hi)
                        } else {
                            $src.split_at(split)
                        };
                        let (mut real, real_tail) = words(lo, $reverse);
                        let (imag, imag_tail) = words(hi, $reverse);
                        let mut slots = $buffer.spare_capacity_mut()[..blocks].iter_mut();
                        for (hi, (lo, slot)) in imag.zip(real.by_ref().zip(slots.by_ref())) {
                            let (x, mask) = values(lo, $reverse);
                            let (y, other) = values(hi, $reverse);
                            let mut block = Complex4::default();
                            store(&mut block, $coefficient(x, mask), $coefficient(y, other));
                            slot.write(block);
                        }
                        // The imaginary half can exist only if the real half is full.
                        let mut imag_tail = imag_tail.map(|word| {
                            let (x, mask) = values(word, $reverse);
                            $coefficient(x, mask)
                        });
                        for (word, slot) in real.zip(slots.by_ref()) {
                            let (x, mask) = values(word, $reverse);
                            let mut block = Complex4::default();
                            store(
                                &mut block,
                                $coefficient(x, mask),
                                imag_tail.take().unwrap_or_else(|| splat(0.)),
                            );
                            slot.write(block);
                        }
                        if let Some(word) = real_tail {
                            let (x, mask) = values(word, $reverse);
                            let mut block = Complex4::default();
                            store(&mut block, $coefficient(x, mask), splat(0.));
                            slots.next().unwrap().write(block);
                        }
                        for slot in slots {
                            slot.write(Complex4::default());
                        }
                        // SAFETY: every slot in the new length was initialized above.
                        unsafe { $buffer.set_len(blocks); }
                    }};
                }
                match term {
                    0 => {
                        pack_term!(pattern, p, true, |_, m| m);
                        pack_term!(text, s, false, |x, m| mul(mul(x, x), m));
                    }
                    1 => {
                        pack_term!(pattern, p, true, |x, m| mul(x, m));
                        pack_term!(text, s, false, |x, m| mul(mul(splat(-2.), x), m));
                    }
                    _ => {
                        pack_term!(pattern, p, true, |x, m| mul(mul(x, x), m));
                        pack_term!(text, s, false, |_, m| m);
                    }
                }
                fft_soa(&mut pattern);
                fft_soa(&mut text);
                with_roots(2 * blocks, |cache| {
                    for (i, ((p, s), out)) in pattern.iter().zip(&text).zip(&mut product).enumerate() {
                        let (br, bi) = load(p);
                        let (mut rr, mut ri) = load(out);
                        let w = eval_twiddle(cache, 1, blocks, i);
                        let wrapped = complex_mul(br, bi, splat(w.re), splat(w.im));
                        for lane in 0..LANES {
                            let (br, bi) = (shift(br, wrapped.0, lane), shift(bi, wrapped.1, lane));
                            let ar = splat(s.re[lane]);
                            let ai = splat(s.im[lane]);
                            multiply_accumulate(&mut rr, &mut ri, ar, ai, br, bi);
                        }
                        store(out, rr, ri);
                    }
                });
            }
            ifft_soa(&mut product);
            let first = p.len() - 1;
            let last = s.len();
            let mut result = Vec::with_capacity(last - first);
            macro_rules! push_range {
                ($field:ident, $start:expr, $end:expr) => {
                    let start = $start;
                    let end = $end;
                    if start < end {
                        let start_block = start / LANES;
                        let end_block = (end - 1) / LANES;
                        let start_lane = start % LANES;
                        let end_lane = (end - 1) % LANES + 1;
                        if start_block == end_block {
                            result.extend(product[start_block].$field[start_lane..end_lane].iter().copied().map(&mut convert));
                        } else {
                            result.extend(product[start_block].$field[start_lane..].iter().copied().map(&mut convert));
                            for block in &product[start_block + 1..end_block] {
                                result.extend(block.$field.map(&mut convert));
                            }
                            result.extend(product[end_block].$field[..end_lane].iter().copied().map(&mut convert));
                        }
                    }
                };
            }
            push_range!(re, first.min(n), last.min(n));
            push_range!(im, first.saturating_sub(n), last.saturating_sub(n));
            result
        }

    };
}

#[inline]
fn words(
    bytes: &[u8],
    reverse: bool,
) -> (impl ExactSizeIterator<Item = [u8; 4]> + '_, Option<[u8; 4]>) {
    let (words, rest) = if reverse {
        let (rest, words) = bytes.as_rchunks();
        (words, rest)
    } else {
        bytes.as_chunks()
    };
    let tail = (!rest.is_empty()).then(|| {
        let mut tail = [b'?'; 4];
        let start = if reverse { 4 - rest.len() } else { 0 };
        tail[start..start + rest.len()].copy_from_slice(rest);
        tail
    });
    let words = (0..words.len()).map(move |i| words[if reverse { words.len() - 1 - i } else { i }]);
    (words, tail)
}

mod scalar {
    use super::partial_fft::{eval_twiddle, scalar::*, with_roots};
    use super::{capacity, words};
    #[inline]
    fn values(mut bytes: [u8; 4], reverse: bool) -> ([f64; 4], [f64; 4]) {
        if reverse {
            bytes.reverse();
        }
        (
            bytes.map(|ch| f64::from(ch) - 128.),
            bytes.map(|ch| f64::from(ch != b'?')),
        )
    }
    matching_kernel!();
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use super::partial_fft::{avx2::*, eval_twiddle, with_roots};
    use super::{capacity, words};
    #[target_feature(enable = "avx2,fma")]
    #[inline]
    fn values(
        bytes: [u8; 4],
        reverse: bool,
    ) -> (std::arch::x86_64::__m256d, std::arch::x86_64::__m256d) {
        use std::arch::x86_64::*;
        let raw = if reverse {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        };
        let raw = _mm_cvtsi32_si128(raw as i32);
        let ch = _mm256_cvtepi32_pd(_mm_cvtepu8_epi32(raw));
        let x = _mm256_sub_pd(ch, _mm256_set1_pd(128.));
        let mask = _mm256_andnot_pd(
            _mm256_cmp_pd::<_CMP_EQ_OQ>(ch, _mm256_set1_pd(63.)),
            _mm256_set1_pd(1.),
        );
        (x, mask)
    }

    matching_kernel!(target_feature(enable = "avx2,fma"));
}

#[cfg(test)]
mod tests {
    use super::{matching_with_limit, scalar, wildcard_pattern_matching};
    use crate::tools::Xorshift;
    use crate::tools::testutil::{
        exhaustive_sequences, integer_cases, sample_usize, sequence_cases,
    };

    #[test]
    fn test_wildcard_pattern_matching() {
        let check = |p: &[u8], s: &[u8], actual: Vec<bool>| {
            let expected: Vec<_> = s
                .windows(p.len())
                .map(|window| {
                    p.iter()
                        .zip(window)
                        .all(|(&a, &b)| a == b || a == b'?' || b == b'?')
                })
                .collect();
            assert_eq!(actual, expected, "pattern={p:?}, text={s:?}");
        };
        let mut rng = Xorshift::default();
        for n in sample_usize(&mut rng, 16, 1..=1024, 0) {
            for c in [0, 1, b'?', 127, 128, 254, 255] {
                let p = vec![c; n];
                check(&p, &p, wildcard_pattern_matching(&p, &p));
                let wildcards = vec![b'?'; n];
                check(&wildcards, &p, wildcard_pattern_matching(&wildcards, &p));
            }
        }
        let bytes: Vec<_> = (0..=u8::MAX).collect();
        for c in 0..=u8::MAX {
            check(&[c], &bytes, wildcard_pattern_matching(&[c], &bytes));
        }
        let inputs: Vec<_> = exhaustive_sequences([0, b'?', u8::MAX], 1..=5).collect();
        let exhaustive = inputs.iter().flat_map(|p| {
            inputs
                .iter()
                .filter(|s| s.len() >= p.len())
                .map(move |s| (p.clone(), s.clone()))
        });
        let mut sampled_rng = Xorshift::default();
        let sampled = sequence_cases(&mut sampled_rng, b'a'..=b'd', 1..=128).map(|mut p| {
            let n = p.len();
            let m = n + rng.random(0usize..256);
            for ch in &mut p {
                if *ch == b'd' {
                    *ch = b'?';
                }
            }
            let mut s: Vec<_> = rng
                .random_iter(b'a'..=b'd')
                .take(m)
                .map(|ch| if ch == b'd' { b'?' } else { ch })
                .collect();
            match rng.random(0..4) {
                0 => p.copy_from_slice(&s[..n]),
                1 => p.fill(b'?'),
                2 => s.fill(b'?'),
                _ => {}
            }
            (p, s)
        });
        let mut input_rng = Xorshift::default();
        let different_bytes = sequence_cases(&mut input_rng, 0..=u8::MAX, 1..=1024).map(|p| {
            let s = p.iter().map(|&c| c ^ 0x80).collect();
            (p, s)
        });
        let swapped = std::iter::once((vec![89, 180], vec![180, 89]));
        for (p, s) in exhaustive
            .chain(sampled)
            .chain(different_bytes)
            .chain(swapped)
        {
            check(&p, &s, wildcard_pattern_matching(&p, &s));
        }
        let limit = 64;
        let mut block_rng = Xorshift::default();
        for m in integer_cases(1usize..=2 * limit + 1) {
            for n in [
                m,
                m + 1,
                m + limit - 1,
                m + limit,
                m + limit + 1,
                4 * limit + 7,
            ] {
                let input: Vec<_> = block_rng
                    .random_iter(0..=u8::MAX)
                    .take(m)
                    .map(|ch| if ch == b'?' { 0 } else { ch })
                    .collect();
                for mask in 0..4 {
                    let mut p = input.clone();
                    if mask & 1 != 0 {
                        for ch in p.iter_mut().skip(1).step_by(3) {
                            *ch = b'?';
                        }
                        p[m - 1] = b'?';
                    }
                    for position in [None, Some(m / 2), Some(m - 1), Some(n - 1)] {
                        let mut s: Vec<_> = input.iter().copied().cycle().take(n).collect();
                        if let Some(i) = position {
                            s[i] ^= 1;
                            if s[i] == b'?' {
                                s[i] ^= 2;
                            }
                        }
                        if mask & 2 != 0 {
                            for ch in s.iter_mut().skip(limit).step_by(5) {
                                *ch = b'?';
                            }
                            s[n - 1] = b'?';
                        }
                        check(&p, &s, matching_with_limit(&p, &s, limit));
                    }
                }
            }
        }
    }

    #[test]
    fn test_wildcard_pattern_matching_scores() {
        let mut rng = Xorshift::default();
        let boundaries = integer_cases(1usize..=129)
            .map(|m| (0..m).map(|i| [0, 1, 127, 128, 254, 255][i % 6]).collect());
        let structured = sequence_cases(&mut rng, 0..=u8::MAX, 1..=129);
        for mut input in boundaries.chain(structured) {
            for ch in &mut input {
                if *ch == b'?' {
                    *ch = 0;
                }
            }
            let m = input.len();
            for n in [m, 2 * m + 3, 8 * m + 17, 1025] {
                for mask in 0..4 {
                    let mut p = input.clone();
                    let mut s: Vec<_> = input.iter().copied().cycle().take(n).collect();
                    s[n / 2] ^= 1;
                    if s[n / 2] == b'?' {
                        s[n / 2] ^= 2;
                    }
                    if mask & 1 != 0 {
                        for ch in p.iter_mut().step_by(5) {
                            *ch = b'?';
                        }
                    }
                    if mask & 2 != 0 {
                        for ch in s.iter_mut().step_by(7) {
                            *ch = b'?';
                        }
                    }
                    let expected: Vec<_> = s
                        .windows(m)
                        .map(|window| {
                            p.iter()
                                .zip(window)
                                .map(|(&a, &b)| {
                                    if a == b'?' || b == b'?' {
                                        0
                                    } else {
                                        let difference = i64::from(a) - i64::from(b);
                                        difference * difference
                                    }
                                })
                                .sum::<i64>() as f64
                        })
                        .collect();
                    let check = |actual: Vec<f64>| {
                        assert_eq!(actual.len(), expected.len());
                        for (actual, expected) in actual.into_iter().zip(&expected) {
                            assert!(
                                (actual - expected).abs() < 0.5,
                                "m={m}, n={n}, mask={mask}, actual={actual}, expected={expected}"
                            );
                        }
                    };
                    check(scalar::run(&p, &s, |x| x));
                    #[cfg(target_arch = "x86_64")]
                    unsafe {
                        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                            check(super::avx2::run(&p, &s, |x| x));
                        }
                    }
                }
            }
        }
    }
}
