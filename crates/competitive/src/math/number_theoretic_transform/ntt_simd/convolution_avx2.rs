use super::*;

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn load_block_avx2(a: *const u32, i: usize) -> __m256i {
    _mm256_loadu_si256(a.add(i << 3) as *const __m256i)
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn store_block_avx2(a: *mut u32, i: usize, x: __m256i) {
    _mm256_storeu_si256(a.add(i << 3) as *mut __m256i, x);
}

#[inline]
#[target_feature(enable = "avx2")]
fn shrink_avx2(x: __m256i, modulus: __m256i) -> __m256i {
    _mm256_min_epu32(x, _mm256_sub_epi32(x, modulus))
}

#[inline]
#[target_feature(enable = "avx2")]
fn normalize_avx2(x: __m256i, modulus: __m256i, modulus2: __m256i) -> __m256i {
    shrink_avx2(shrink_avx2(x, modulus2), modulus)
}

#[inline]
#[target_feature(enable = "avx2")]
fn lazy_sub_avx2(x: __m256i, y: __m256i, modulus: __m256i) -> __m256i {
    _mm256_add_epi32(x, _mm256_sub_epi32(modulus, y))
}

#[inline]
#[target_feature(enable = "avx2")]
fn update_root_avx2(root: __m256i, rate: __m256i, modulus: __m256i) -> __m256i {
    let correction = montgomery_simd::mul_epu32_256(root, rate);
    let product = _mm256_mul_epu32(root, _mm256_srli_epi64::<32>(rate));
    let correction = _mm256_mul_epu32(correction, modulus);
    shrink_avx2(
        _mm256_srli_epi64::<32>(_mm256_add_epi64(product, correction)),
        modulus,
    )
}

#[inline]
#[target_feature(enable = "avx2")]
fn packed_rate_avx2<M>(index: usize, inverse: bool) -> __m256i
where
    M: Montgomery32NttModulus,
{
    let rate = if inverse {
        &M::INFO.inv_rate3_packed[index]
    } else {
        &M::INFO.rate3_packed[index]
    };
    unsafe { _mm256_loadu_si256(rate.as_ptr().cast()) }
}

// With q = floor(w * 2^32 / p), x*w - high32(x*q)*p is below 2p.
macro_rules! shoup_product {
    ($name:ident, $feature:literal, $vector:ty, $product:ident, $shift:ident,
     $pack:expr, $low:ident, $sub:ident) => {
        #[inline]
        #[target_feature(enable = $feature)]
        fn $name(x: $vector, factor: $vector, quotient: $vector, modulus: $vector) -> $vector {
            let even = $shift::<32>($product(x, quotient));
            let odd = $product($shift::<32>(x), quotient);
            $sub($low(x, factor), $low(($pack)(even, odd), modulus))
        }
    };
}
shoup_product!(
    shoup_mul_256,
    "avx2",
    __m256i,
    _mm256_mul_epu32,
    _mm256_srli_epi64,
    |a, b| _mm256_blend_epi32::<0xaa>(a, b),
    _mm256_mullo_epi32,
    _mm256_sub_epi32
);
shoup_product!(
    shoup_mul_512,
    "avx512f",
    __m512i,
    _mm512_mul_epu32,
    _mm512_srli_epi64,
    |a, b| _mm512_mask_blend_epi32(0xaaaa, a, b),
    _mm512_mullo_epi32,
    _mm512_sub_epi32
);
#[inline]
#[target_feature(enable = "avx2")]
fn block_factors<M>(root: __m256i) -> [(__m256i, __m256i); 3]
where
    M: Montgomery32NttModulus,
{
    // For a nonzero Montgomery root r, q = floor(2^32 * (r / 2^32 mod p) / p)
    // equals r * (-1/p) modulo 2^32, and the ordinary root is 1 + high32(q*p).
    let quotient = montgomery_simd::mul_epu32_256(root, _mm256_set1_epi32(M::R as i32));
    let factor = _mm256_add_epi32(
        _mm256_set1_epi32(1),
        _mm256_srli_epi64::<32>(_mm256_mul_epu32(quotient, _mm256_set1_epi32(M::MOD as i32))),
    );
    let gather = |x| _mm256_permutevar8x32_epi32(x, _mm256_setr_epi32(0, 2, 4, 0, 0, 2, 4, 0));
    let factor = gather(factor);
    let quotient = gather(quotient);
    [
        (
            _mm256_shuffle_epi32::<0x00>(factor),
            _mm256_shuffle_epi32::<0x00>(quotient),
        ),
        (
            _mm256_shuffle_epi32::<0x55>(factor),
            _mm256_shuffle_epi32::<0x55>(quotient),
        ),
        (
            _mm256_shuffle_epi32::<0xaa>(factor),
            _mm256_shuffle_epi32::<0xaa>(quotient),
        ),
    ]
}

macro_rules! block_butterfly {
    ($forward:ident,$inverse:ident,$features:literal,$step:literal,$broadcast:expr,
    $load:ident,$store:ident,$add:ident,$sub:ident,$min:ident,$mul:path,$add_mod:path,$sub_mod:path) => {
        #[inline]
        #[target_feature(enable=$features)]
        unsafe fn $forward<M, const FIRST: bool>(base: *mut u32, quarter: usize, root: __m256i)
        where
            M: Montgomery32NttModulus,
        {
            let modulus = ($broadcast)(_mm256_set1_epi32(M::MOD as i32));
            let modulus2 = ($broadcast)(_mm256_set1_epi32((M::MOD * 2) as i32));
            let imag = ($broadcast)(_mm256_set1_epi32(M::reduce(M::INFO.root[2] as u64) as i32));
            let imag_r = ($broadcast)(_mm256_set1_epi32(M::INFO.root[2].wrapping_mul(M::R) as i32));
            let [(r1, r1_r), (r2, r2_r), (nr3, nr3_r)] =
                block_factors::<M>(root).map(|(x, y)| (($broadcast)(x), ($broadcast)(y)));
            let shrink = |x, m| $min(x, $sub(x, m));
            let lazy_sub = |x, y, m| $add(x, $sub(m, y));

            let mut j = 0;
            while j < quarter {
                let p0 = j << 3;
                let x0 = $load(base.add(p0).cast());
                let x1 = $load(base.add(p0 + (quarter << 3)).cast());
                let x2 = $load(base.add(p0 + (quarter << 4)).cast());
                let x3 = $load(base.add(p0 + quarter * 24).cast());
                let (h0, h1, h2, h3) = if FIRST {
                    let h0 = $add_mod(x0, x2, modulus2);
                    let h1 = $add_mod(x1, x3, modulus2);
                    let h2 = $sub_mod(x0, x2, modulus2);
                    let h3 = $mul(lazy_sub(x1, x3, modulus2), imag, imag_r, modulus);
                    (h0, h1, h2, h3)
                } else {
                    let g1 = $mul(x1, r1, r1_r, modulus);
                    let ng3 = $mul(x3, nr3, nr3_r, modulus);
                    let g2 = $mul(x2, r2, r2_r, modulus);
                    let g0 = shrink(x0, modulus2);
                    let h3 = $mul($add(g1, ng3), imag, imag_r, modulus);
                    let h1 = $sub_mod(g1, ng3, modulus2);
                    let h0 = $add_mod(g0, g2, modulus2);
                    let h2 = $sub_mod(g0, g2, modulus2);
                    (h0, h1, h2, h3)
                };
                // Only y0 feeds the next first group; keep its inputs below 2*MOD.
                let mut y0 = if FIRST {
                    $add_mod(h0, h1, modulus2)
                } else {
                    $add(h0, h1)
                };
                let mut y1 = lazy_sub(h0, h1, modulus2);
                let mut y2 = $add(h2, h3);
                let mut y3 = lazy_sub(h2, h3, modulus2);
                if FIRST && quarter == 1 {
                    y0 = shrink(shrink(y0, modulus2), modulus);
                    y1 = shrink(shrink(y1, modulus2), modulus);
                    y2 = shrink(shrink(y2, modulus2), modulus);
                    y3 = shrink(shrink(y3, modulus2), modulus);
                }
                $store(base.add(p0).cast(), y0);
                $store(base.add(p0 + (quarter << 3)).cast(), y1);
                $store(base.add(p0 + (quarter << 4)).cast(), y2);
                $store(base.add(p0 + quarter * 24).cast(), y3);
                j += $step;
            }
        }
        #[inline]
        #[target_feature(enable=$features)]
        unsafe fn $inverse<M, const STRIDE: usize>(
            base: *mut u32,
            quarter: usize,
            root: __m256i,
            inv: u32,
            first: bool,
            last: bool,
        ) where
            M: Montgomery32NttModulus,
        {
            let modulus = ($broadcast)(_mm256_set1_epi32(M::MOD as i32));
            let modulus2 = ($broadcast)(_mm256_set1_epi32((M::MOD * 2) as i32));
            let imag = ($broadcast)(_mm256_set1_epi32(M::reduce(M::INFO.root[2] as u64) as i32));
            let imag_r = ($broadcast)(_mm256_set1_epi32(M::INFO.root[2].wrapping_mul(M::R) as i32));
            let [(r1, r1_r), (r2, r2_r), (r3, r3_r)] =
                block_factors::<M>(root).map(|(x, y)| (($broadcast)(x), ($broadcast)(y)));
            let shrink = |x, m| $min(x, $sub(x, m));
            let lazy_sub = |x, y, m| $add(x, $sub(m, y));
            let inv_vec = ($broadcast)(_mm256_set1_epi32(M::reduce(inv as u64) as i32));
            let inv_r = ($broadcast)(_mm256_set1_epi32(inv.wrapping_mul(M::R) as i32));
            let mut j = 0;
            while j < quarter {
                let p0 = j << 3;
                let x0 = $load(base.add(p0).cast());
                let x1 = $load(base.add(p0 + (quarter << 3)).cast());
                let x2 = $load(base.add(p0 + (quarter << 4)).cast());
                let x3 = $load(base.add(p0 + quarter * 24).cast());
                let g3 = $mul(lazy_sub(x3, x2, modulus2), imag, imag_r, modulus);
                let g2 = $add_mod(x2, x3, modulus2);
                let g0 = $add_mod(x0, x1, modulus2);
                let g1 = $sub_mod(x0, x1, modulus2);
                let h2 = lazy_sub(g0, g2, modulus2);
                let h3 = lazy_sub(g1, g3, modulus2);
                let h0 = $add(g0, g2);
                let h1 = $add(g1, g3);
                let mut y0 = if quarter == STRIDE {
                    $mul(h0, inv_vec, inv_r, modulus)
                } else {
                    shrink(h0, modulus2)
                };
                let (mut y1, mut y2, mut y3) = if first {
                    (
                        shrink(h1, modulus2),
                        $sub_mod(g0, g2, modulus2),
                        $sub_mod(g1, g3, modulus2),
                    )
                } else {
                    (
                        $mul(h1, r1, r1_r, modulus),
                        $mul(h2, r2, r2_r, modulus),
                        $mul(h3, r3, r3_r, modulus),
                    )
                };
                if last {
                    y0 = shrink(y0, modulus);
                    y1 = shrink(y1, modulus);
                    y2 = shrink(y2, modulus);
                    y3 = shrink(y3, modulus);
                }
                $store(base.add(p0).cast(), y0);
                $store(base.add(p0 + (quarter << 3)).cast(), y1);
                $store(base.add(p0 + (quarter << 4)).cast(), y2);
                $store(base.add(p0 + quarter * 24).cast(), y3);
                j += $step;
            }
        }
    };
}
block_butterfly!(
    ntt_butterfly_avx2,
    intt_butterfly_avx2,
    "avx2",
    1,
    |x| x,
    _mm256_loadu_si256,
    _mm256_storeu_si256,
    _mm256_add_epi32,
    _mm256_sub_epi32,
    _mm256_min_epu32,
    shoup_mul_256,
    montgomery_simd::add_mod_256,
    montgomery_simd::sub_mod_256
);
block_butterfly!(
    ntt_butterfly_avx512,
    intt_butterfly_avx512,
    "avx2,avx512f,avx512dq,avx512bw,avx512vl,avx512cd",
    2,
    _mm512_broadcast_i64x4,
    _mm512_loadu_si512,
    _mm512_storeu_si512,
    _mm512_add_epi32,
    _mm512_sub_epi32,
    _mm512_min_epu32,
    shoup_mul_512,
    montgomery_simd::add_mod_512,
    montgomery_simd::sub_mod_512
);
#[inline]
unsafe fn reflect_group<M, const AFTER: bool>(
    a: *const u32,
    b: *mut u32,
    quarter: usize,
    width: usize,
) where
    M: Montgomery32NttModulus,
{
    if quarter * (if AFTER { 8 } else { 16 }) != width {
        return;
    }
    // Reflection commutes with the earlier butterflies. At this stage it either
    // changes signs of adjacent input blocks or exchanges adjacent output blocks.
    let src = unsafe { std::slice::from_raw_parts(a, quarter * 32) };
    let dst = unsafe { std::slice::from_raw_parts_mut(b, quarter * 32) };
    let two = M::mod_add(M::N1, M::N1);
    for (i, out) in dst.chunks_exact_mut(width).enumerate() {
        let index = if AFTER { i ^ 1 } else { i };
        let block = &src[index * width..][..width];
        if AFTER || i == 0 {
            for (out, &v) in out.iter_mut().zip(block) {
                let v = v.min(v.wrapping_sub(M::MOD * 2));
                *out = M::MOD - v.min(v.wrapping_sub(M::MOD));
            }
            out[0] = M::mod_add(out[0] % M::MOD, two);
        } else {
            out.copy_from_slice(block);
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
unsafe fn reflected_butterfly<M, const FIRST: bool>(
    a: *const u32,
    b: *mut u32,
    quarter: usize,
    width: usize,
    root: __m256i,
) where
    M: Montgomery32NttModulus,
{
    if quarter * 8 < width {
        reflect_group::<M, false>(a, b, quarter, width);
        ntt_butterfly_avx2::<M, FIRST>(b, quarter, root);
    }
}

// Eight groups of stride blocks. The input is canonical with a zero upper half.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn radix8_avx2<M>(a: *mut u32, stride: usize)
where
    M: Montgomery32NttModulus,
{
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_set1_epi32((M::MOD * 2) as i32);
    let imag = M::INFO.root[2];
    let root = M::INFO.root[3];
    let root3 = M::mod_mul(root, imag);
    let add = |x, y| _mm256_add_epi32(x, y);
    let sub = |x, y| lazy_sub_avx2(x, y, modulus2);
    let shrink = |x| shrink_avx2(x, modulus2);
    let mul = |x, w: u32| {
        let factor = _mm256_set1_epi32(M::reduce(w as u64) as i32);
        let quotient = _mm256_set1_epi32(w.wrapping_mul(M::R) as i32);
        shoup_mul_256(x, factor, quotient, modulus)
    };
    for i in 0..stride {
        let load = |j: usize| load_block_avx2(a, i + j * stride);
        let [x0, x1, x2, x3] = std::array::from_fn(load);
        let a0 = add(x0, x2);
        let a1 = add(x1, x3);
        let a2 = lazy_sub_avx2(x0, x2, modulus);
        let a3 = mul(lazy_sub_avx2(x1, x3, modulus), imag);
        let t2 = mul(x2, imag);
        let t3 = mul(x3, imag);
        let b0 = shrink(add(x0, t2));
        let b1 = mul(add(x1, t3), root);
        let b2 = shrink(sub(x0, t2));
        let b3 = mul(sub(x1, t3), root3);
        // Only the first group feeds another identity butterfly. Its
        // bound is 2p, while the other seven groups may reach 4p-1.
        let values = [
            shrink(add(a0, a1)),
            sub(a0, a1),
            add(a2, a3),
            sub(a2, a3),
            add(b0, b1),
            sub(b0, b1),
            add(b2, b3),
            sub(b2, b3),
        ];
        for (j, x) in values.into_iter().enumerate() {
            let x = if stride == 1 {
                normalize_avx2(x, modulus, modulus2)
            } else {
                x
            };
            store_block_avx2(a, i + j * stride, x);
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn upper_roots<M, const STRIDE: usize>(
    roots: &mut [__m256i; 16],
    log_n: usize,
    inverse_scale: Option<u32>,
) where
    M: Montgomery32NttModulus,
{
    // Starting halfway through the bit-reversed frequencies adds one bit to
    // the first exponent at every radix-four level. Subsequent rates are unchanged.
    let powers = if inverse_scale.is_some() {
        &M::INFO.inv_root
    } else {
        &M::INFO.root
    };
    let first = STRIDE.trailing_zeros() as usize / 2;
    for (j, root) in roots.iter_mut().take(log_n / 2).enumerate().skip(first) {
        let i = log_n + 1 - 2 * j;
        let mut x = powers[i];
        let mut y = powers[i - 1];
        let mut z = M::mod_mul(x, y);
        if let Some(scale) = inverse_scale {
            if j == first {
                x = M::mod_mul(x, scale);
                y = M::mod_mul(y, scale);
                z = M::mod_mul(z, scale);
            }
        } else {
            z = M::MOD - z;
        }
        *root = _mm256_setr_epi32(x as i32, 0, y as i32, 0, z as i32, 0, 0, 0);
    }
}

#[target_feature(enable = "avx2")]
unsafe fn ntt_blocks_avx2<M, const REFLECT: bool, const NEGACYCLIC: bool, const STRIDE: usize>(
    a: *mut u32,
    n: usize,
    input_len: Option<usize>,
    reflected: *mut u32,
    width: usize,
) where
    M: Montgomery32NttModulus,
{
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_set1_epi32(M::MOD.wrapping_mul(2) as i32);
    let wide = matches!(simd_backend(), SimdBackend::Avx512);
    let imag = M::INFO.root[2];
    let imag_r = _mm256_set1_epi32(imag.wrapping_mul(M::R) as i32);
    let imag = _mm256_set1_epi32(imag as i32);
    let initial_root = _mm256_setr_epi32(
        M::INFO.root[3] as i32,
        0,
        M::INFO.root[2] as i32,
        0,
        (M::MOD - M::mod_mul(M::INFO.root[2], M::INFO.root[3])) as i32,
        0,
        0,
        0,
    );
    let log_n = n.trailing_zeros() as usize;
    let mut roots = [initial_root; 16];
    if NEGACYCLIC {
        upper_roots::<M, STRIDE>(&mut roots, log_n, None);
    }
    let nn = n >> (log_n & 1);
    let tile_len = n.min(64);
    let mut stage_log = log_n & !1;
    if nn != n
        && let Some(input_len) = input_len
    {
        if input_len <= nn << 3 {
            radix8_avx2::<M>(a, nn / 4);
            stage_log -= 2;
        } else {
            let mut i = 0;
            while i < nn {
                let x0 = load_block_avx2(a, i);
                let x1 = load_block_avx2(a, nn + i);
                let x1 = if NEGACYCLIC {
                    montgomery_simd::montgomery_mul_256_fixed(x1, imag, imag_r, modulus)
                } else {
                    x1
                };
                store_block_avx2(a, i, montgomery_simd::add_mod_256(x0, x1, modulus2));
                store_block_avx2(a, nn + i, lazy_sub_avx2(x0, x1, modulus2));
                i += 1;
            }
        }
    } else if input_len.is_some_and(|len| len <= n << 2) {
        let quarter = n >> 2;
        let mut i = 0;
        while i < quarter {
            let x0 = load_block_avx2(a, i);
            let x1 = load_block_avx2(a, quarter + i);
            let x3 = montgomery_simd::montgomery_mul_256_fixed(x1, imag, imag_r, modulus);
            store_block_avx2(a, i, _mm256_add_epi32(x0, x1));
            store_block_avx2(a, quarter + i, lazy_sub_avx2(x0, x1, modulus2));
            store_block_avx2(a, 2 * quarter + i, _mm256_add_epi32(x0, x3));
            store_block_avx2(a, 3 * quarter + i, lazy_sub_avx2(x0, x3, modulus2));
            i += 1;
        }
        stage_log -= 2;
    }
    if stage_log == 0 {
        return;
    }
    let max_stage_log = stage_log;
    while stage_log >= 2 + STRIDE.trailing_zeros() as usize {
        let quarter = 1 << (stage_log - 2);
        if REFLECT {
            reflected_butterfly::<M, true>(a, reflected, quarter, width, initial_root);
        }
        if NEGACYCLIC {
            if stage_log <= 6 {
                break;
            }
            let root = &mut roots[(stage_log - 2) / 2];
            if wide {
                ntt_butterfly_avx512::<M, false>(a, quarter, *root);
            } else {
                ntt_butterfly_avx2::<M, false>(a, quarter, *root);
            }
            *root = update_root_avx2(*root, packed_rate_avx2::<M>(0, false), modulus);
        } else if wide && quarter > 1 {
            ntt_butterfly_avx512::<M, true>(a, quarter, initial_root);
        } else {
            ntt_butterfly_avx2::<M, true>(a, quarter, initial_root);
        }
        if REFLECT {
            reflect_group::<M, true>(a, reflected, quarter, width);
        }
        stage_log -= 2;
    }
    stage_log = max_stage_log.min(6);
    let mut tile = 0;
    while tile < n {
        let base = a.add(tile << 3);
        let mut group_len = 1usize << stage_log;
        let mut quarter = group_len >> 2;
        while quarter > 1 {
            let root_slot = (stage_log - 2) >> 1;
            let mut root = roots[root_slot];
            let mut i = if tile == 0 && (!NEGACYCLIC || stage_log > 6) {
                group_len
            } else {
                0
            };
            let mut group = (tile + i) >> stage_log;
            while i < tile_len {
                let current = root;
                root = update_root_avx2(
                    root,
                    packed_rate_avx2::<M>((!group).trailing_zeros() as usize, false),
                    modulus,
                );
                let base = base.add(i << 3);
                if REFLECT {
                    let out = reflected.add((tile + i) << 3);
                    reflected_butterfly::<M, false>(base, out, quarter, width, current);
                }
                if wide {
                    ntt_butterfly_avx512::<M, false>(base, quarter, current);
                } else {
                    ntt_butterfly_avx2::<M, false>(base, quarter, current);
                }
                if REFLECT {
                    let out = reflected.add((tile + i) << 3);
                    reflect_group::<M, true>(base, out, quarter, width);
                }
                i += group_len;
                group += 1;
            }
            roots[root_slot] = root;
            group_len = quarter;
            quarter >>= 2;
            stage_log -= 2;
        }
        // A row of 32 lanes spans a whole radix-four group. Its entries
        // belong to independent polynomials and must not be mixed.
        if STRIDE == 4 {
            for j in tile..tile + tile_len {
                let y = normalize_avx2(load_block_avx2(a, j), modulus, modulus2);
                store_block_avx2(a, j, y);
            }
        } else {
            // Final-stage roots are used once; skip precomputing root*R.
            let r = _mm256_set1_epi32(M::R as i32);
            let store = |i, y| store_block_avx2(a, i, normalize_avx2(y, modulus, modulus2));
            let mut root = roots[0];
            let mut i = tile + if tile == 0 && !NEGACYCLIC { 4 } else { 0 };
            while i < tile + tile_len {
                if REFLECT {
                    let out = reflected.add(i << 3);
                    reflected_butterfly::<M, false>(a.add(i << 3), out, 1, width, root);
                    for j in 0..4 {
                        let v = load_block_avx2(out, j);
                        store_block_avx2(out, j, normalize_avx2(v, modulus, modulus2));
                    }
                }
                let r1 =
                    _mm256_permutevar8x32_epi32(root, _mm256_setr_epi32(0, 2, 0, 4, 0, 2, 0, 4));
                root = update_root_avx2(
                    root,
                    packed_rate_avx2::<M>((!(i >> 2)).trailing_zeros() as usize, false),
                    modulus,
                );
                let r2 = _mm256_shuffle_epi32::<0x55>(r1);
                let nr3 = _mm256_shuffle_epi32::<0xff>(r1);
                let x0 = load_block_avx2(a, i);
                let x1 = load_block_avx2(a, i + 1);
                let x2 = load_block_avx2(a, i + 2);
                let x3 = load_block_avx2(a, i + 3);
                let g1 = montgomery_simd::montgomery_mul_256(
                    x1,
                    _mm256_shuffle_epi32::<0xa0>(r1),
                    r,
                    modulus,
                );
                let ng3 = montgomery_simd::montgomery_mul_256(x3, nr3, r, modulus);
                let g2 = montgomery_simd::montgomery_mul_256(x2, r2, r, modulus);
                let g0 = shrink_avx2(x0, modulus2);
                let h3 = montgomery_simd::montgomery_mul_256_fixed(
                    _mm256_add_epi32(g1, ng3),
                    imag,
                    imag_r,
                    modulus,
                );
                let h1 = montgomery_simd::sub_mod_256(g1, ng3, modulus2);
                let h0 = montgomery_simd::add_mod_256(g0, g2, modulus2);
                let h2 = montgomery_simd::sub_mod_256(g0, g2, modulus2);
                store(i, _mm256_add_epi32(h0, h1));
                store(i + 1, lazy_sub_avx2(h0, h1, modulus2));
                store(i + 2, _mm256_add_epi32(h2, h3));
                store(i + 3, lazy_sub_avx2(h2, h3, modulus2));
                i += 4;
            }
            roots[0] = root;
        }

        tile += tile_len;
        if tile < n {
            stage_log = (tile.trailing_zeros() as usize & !1).min(max_stage_log);
        }
    }
}

#[target_feature(enable = "avx2")]
pub unsafe fn inverse_transform_blocks_avx2<M, const NEGACYCLIC: bool, const STRIDE: usize>(
    f: &mut [MInt<M>],
    scale: u32,
) where
    M: Montgomery32NttModulus,
{
    let n = f.len() / 8;
    let a = f.as_mut_ptr().cast::<u32>();
    // Montgomery reduction divides by 2^32, so a shift supplies the inverse length.
    let inv = M::reduce((scale as u64) << (32 - (n / STRIDE).trailing_zeros()));
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_set1_epi32(M::MOD.wrapping_mul(2) as i32);
    let wide = matches!(simd_backend(), SimdBackend::Avx512);

    let initial_root = _mm256_setr_epi32(M::N1 as i32, 0, M::N1 as i32, 0, M::N1 as i32, 0, 0, 0);
    let log_n = n.trailing_zeros() as usize;
    let mut roots = [initial_root; 16];
    let nn = n >> (log_n & 1);
    let tile_len = n.min(64);
    let inv_vec = _mm256_set1_epi32(inv as i32);

    roots[STRIDE.trailing_zeros() as usize / 2] = inv_vec;
    if NEGACYCLIC {
        upper_roots::<M, STRIDE>(&mut roots, log_n, Some(inv));
    }
    let mut tile = 0;
    while tile < n {
        let max_stage_log = (tile + tile_len).trailing_zeros() as usize;
        let mut stage_log = 2 + STRIDE.trailing_zeros() as usize;
        let mut group_len = 4 * STRIDE;
        let mut quarter = STRIDE;
        while stage_log <= max_stage_log {
            let offset = tile + tile_len - group_len.max(tile_len);
            let base = a.add(offset << 3);
            let mut i = 0;
            let root_slot = (stage_log - 2) >> 1;
            let mut root = roots[root_slot];
            let mut group = (tile + i) >> stage_log;
            while i < tile_len {
                let current = root;
                root = update_root_avx2(
                    root,
                    packed_rate_avx2::<M>((!group).trailing_zeros() as usize, true),
                    modulus,
                );
                let base = base.add(i << 3);
                let last = group_len == n;
                let first = group == 0 && !NEGACYCLIC && quarter > STRIDE;
                if quarter == 1 {
                    intt_butterfly_avx2::<M, STRIDE>(base, 1, current, inv, false, false);
                } else if wide {
                    intt_butterfly_avx512::<M, STRIDE>(base, quarter, current, inv, first, last);
                } else if first {
                    intt_butterfly_avx2::<M, STRIDE>(base, quarter, current, inv, true, last);
                } else {
                    intt_butterfly_avx2::<M, STRIDE>(
                        base,
                        quarter,
                        current,
                        inv,
                        false,
                        NEGACYCLIC && last,
                    );
                }
                i += group_len;
                group += 1;
            }
            roots[root_slot] = root;
            quarter = group_len;
            group_len <<= 2;
            stage_log += 2;
        }
        tile += tile_len;
    }
    if nn != n {
        let mut i = 0;
        while i < nn {
            let x0 = load_block_avx2(a, i);
            let x1 = load_block_avx2(a, nn + i);
            store_block_avx2(
                a,
                i,
                shrink_avx2(montgomery_simd::add_mod_256(x0, x1, modulus2), modulus),
            );
            let mut y = montgomery_simd::sub_mod_256(x0, x1, modulus2);
            if NEGACYCLIC {
                let w = M::INFO.inv_root[2];
                y = montgomery_simd::montgomery_mul_256_fixed(
                    y,
                    _mm256_set1_epi32(w as i32),
                    _mm256_set1_epi32(w.wrapping_mul(M::R) as i32),
                    modulus,
                );
            }
            store_block_avx2(a, nn + i, shrink_avx2(y, modulus));
            i += 1;
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn reduce_sum_avx2(even: __m256i, odd: __m256i, r_vec: __m256i, mod_vec: __m256i) -> __m256i {
    let even_m = _mm256_mul_epu32(even, r_vec);
    let odd_m = _mm256_mul_epu32(odd, r_vec);
    let even = _mm256_add_epi64(even, _mm256_mul_epu32(even_m, mod_vec));
    let odd = _mm256_add_epi64(odd, _mm256_mul_epu32(odd_m, mod_vec));
    _mm256_or_si256(_mm256_bsrli_epi128::<4>(even), odd)
}

#[target_feature(enable = "avx2")]
unsafe fn convolve_8_avx2<M>(f: *mut u32, g: *const u32, n: usize)
where
    M: Montgomery32NttModulus,
{
    const TILE: usize = 64;
    let mod_vec = _mm256_set1_epi32(M::MOD as i32);
    let mod2_vec = _mm256_set1_epi32(M::MOD.wrapping_add(M::MOD) as i32);
    let r_vec = _mm256_set1_epi32(M::R as i32);
    let mut root = M::N1;
    let wide = matches!(simd_backend(), SimdBackend::Avx512);
    for tile in (0..n).step_by(TILE) {
        let count = (n - tile).min(TILE);
        let mut work = std::mem::MaybeUninit::<[__m256i; 2 * TILE + 1]>::uninit();
        let work = work.as_mut_ptr().cast::<u32>();
        // The shifted load for the last leaf reads one unused word past the tile.
        work.add(16 * count).write(0);
        // Each pair of vectors stores the wrapped and unwrapped coefficients of one leaf.
        for group in (0..count).step_by(4) {
            let imag_root = M::mod_mul(root, M::INFO.root[2]);
            for (j, weight) in [
                root,
                M::MOD.wrapping_mul(2) - root,
                imag_root,
                M::MOD.wrapping_mul(2) - imag_root,
            ]
            .into_iter()
            .enumerate()
            {
                let k = group + j;
                let ff = load_block_avx2(f, tile + k);
                // ff, g < MOD and fw < 3 * MOD / 2, so the sum reduces below 4 * MOD.
                let fw = montgomery_simd::montgomery_mul_256_fixed(
                    ff,
                    _mm256_set1_epi32(weight as i32),
                    _mm256_set1_epi32(weight.wrapping_mul(M::R) as i32),
                    mod_vec,
                );
                _mm256_store_si256(work.add(k << 4).cast(), fw);
                _mm256_store_si256(work.add((k << 4) + 8).cast(), ff);
            }

            let rate = M::INFO.rate3_packed[((tile + group + 4) >> 2).trailing_zeros() as usize][1];
            root = M::mod_mul(root, rate);
        }
        if wide {
            convolve_8_tile_avx512::<M>(f.add(tile << 3), g.add(tile << 3), work, count);
            continue;
        }
        for group in (0..count).step_by(4) {
            let mut even = [_mm256_setzero_si256(); 4];
            let mut odd = [_mm256_setzero_si256(); 4];
            let mut l = 0;
            while l < 8 {
                let mut j = 0;
                while j < 4 {
                    let base = work.add(((group + j) << 4) + 8 - l);
                    let x = _mm256_loadu_si256(base.cast());
                    let shifted = _mm256_loadu_si256(base.add(1).cast());
                    let y = _mm256_set1_epi32(*g.add(((tile + group + j) << 3) + l) as i32);
                    even[j] = _mm256_add_epi64(even[j], _mm256_mul_epu32(x, y));
                    odd[j] = _mm256_add_epi64(odd[j], _mm256_mul_epu32(shifted, y));
                    j += 1;
                }
                l += 1;
            }
            let mut j = 0;
            while j < 4 {
                let x = reduce_sum_avx2(even[j], odd[j], r_vec, mod_vec);
                // Repeated products must preserve the canonical input range.
                store_block_avx2(f, tile + group + j, normalize_avx2(x, mod_vec, mod2_vec));
                j += 1;
            }
        }
    }
}

#[target_feature(enable = "avx2,avx512f,avx512dq")]
unsafe fn convolve_8_tile_avx512<M>(f: *mut u32, g: *const u32, work: *const u32, count: usize)
where
    M: Montgomery32NttModulus,
{
    let modulus = _mm512_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_set1_epi32((2 * M::MOD) as i32);
    let r = _mm512_set1_epi32(M::R as i32);
    for group in (0..count).step_by(4) {
        let mut sum = [_mm512_setzero_si512(); 4];
        for l in 0..8 {
            for (j, sum) in sum.iter_mut().enumerate() {
                let block = group + j;
                let x = _mm256_loadu_si256(work.add((block << 4) + 8 - l).cast());
                let x = _mm512_cvtepu32_epi64(x);
                let y = _mm512_set1_epi32(*g.add((block << 3) + l) as i32);
                *sum = _mm512_add_epi64(*sum, _mm512_mul_epu32(x, y));
            }
        }
        // Read all of g in the group before writing f because they may alias in a square.
        for (j, sum) in sum.into_iter().enumerate() {
            let m = montgomery_simd::mul_epu32_512(sum, r);
            let reduced = _mm512_add_epi64(sum, _mm512_mul_epu32(m, modulus));
            let reduced = _mm512_cvtepi64_epi32(_mm512_srli_epi64::<32>(reduced));
            let reduced = normalize_avx2(reduced, _mm512_castsi512_si256(modulus), modulus2);
            store_block_avx2(f, group + j, reduced);
        }
    }
}

// The first butterfly initializes the reserved upper half only for a supported
// power-of-two transform size (at least 64 coefficients).
#[target_feature(enable = "avx2")]
pub unsafe fn transform_blocks_avx2<M>(f: &mut Vec<MInt<M>>, size: usize)
where
    M: Montgomery32NttModulus,
{
    transform_block_buffer::<M, _>(f, size);
}

// T must be u32 or its transparent MInt<M> representation.
#[target_feature(enable = "avx2")]
unsafe fn transform_block_buffer<M, T>(f: &mut Vec<T>, size: usize)
where
    M: Montgomery32NttModulus,
    T: Zero,
{
    let input_len = f.len().min(size);
    f.reserve(size - input_len);
    advise_huge_pages(f);
    // The first butterfly writes the upper half without reading it when that half is zero.
    f.resize_with(
        if input_len <= size / 2 {
            size / 2
        } else {
            size
        },
        Zero::zero,
    );
    ntt_blocks_avx2::<M, false, false, 1>(
        f.as_mut_ptr().cast(),
        size / 8,
        Some(input_len),
        std::ptr::null_mut(),
        0,
    );
    f.set_len(size);
}

#[target_feature(enable = "avx2")]
pub unsafe fn multiply_blocks_avx2<M>(f: &mut [MInt<M>], g: Option<&[MInt<M>]>)
where
    M: Montgomery32NttModulus,
{
    let n = f.len() >> 3;
    let f = f.as_mut_ptr() as *mut u32;
    let g = g.map_or(f.cast_const(), |g| g.as_ptr().cast());
    convolve_8_avx2::<M>(f, g, n);
}

#[target_feature(enable = "avx2")]
pub unsafe fn convolve_scaled_blocks<T, M>(
    a: &[T],
    b: &[T],
    size: usize,
    encode: impl Fn(&T) -> MInt<M>,
    scale: u32,
    scratch: &mut Vec<u32>,
) -> Vec<MInt<M>>
where
    M: Montgomery32NttModulus,
{
    let transform = |input: &[T], dst: &mut Vec<u32>| {
        dst.clear();
        dst.reserve(size);
        advise_huge_pages(dst);
        let half = size / 2;
        if size.trailing_zeros() & 1 == 0 && input.len() <= half {
            // With an odd number of block stages, encode directly into both
            // outputs of the initial radix-two butterfly (x, 0) -> (x, x).
            let (lo, hi) = dst.spare_capacity_mut()[..size].split_at_mut(half);
            for ((lo, hi), x) in lo.iter_mut().zip(&mut *hi).zip(input) {
                let y = encode(x).into_raw();
                lo.write(y);
                hi.write(y);
            }
            lo[input.len()..].fill(std::mem::MaybeUninit::new(0));
            hi[input.len()..].fill(std::mem::MaybeUninit::new(0));
            ntt_blocks_avx2::<M, false, false, 1>(
                dst.as_mut_ptr(),
                size / 8,
                None,
                std::ptr::null_mut(),
                0,
            );
            dst.set_len(size);
        } else {
            dst.extend(input.iter().map(|x| encode(x).into_raw()));
            transform_block_buffer::<M, _>(dst, size);
        }
    };
    let mut f = Vec::new();
    transform(a, &mut f);
    transform(b, scratch);
    let mut f: Vec<_> = f.into_iter().map(MInt::<M>::new_unchecked).collect();
    convolve_8_avx2::<M>(f.as_mut_ptr().cast(), scratch.as_ptr(), size / 8);
    inverse_transform_blocks_avx2::<_, false, 1>(&mut f, scale);
    f.truncate(a.len() + b.len() - 1);
    f
}

#[target_feature(enable = "avx2")]
pub fn reconstruct_mint_avx2(
    mut residues: [Vec<u32>; 3],
    reciprocals: [u64; 3],
    weights: [u64; 3],
    correction: u64,
    modulus: u64,
) -> Vec<u32> {
    let len = residues[0].len();
    for row in &mut residues {
        row.resize(len.next_multiple_of(4), 0);
    }
    let [mut x, y, z] = residues;
    let splat = |c: u64| _mm256_set1_epi32(c as i32);
    let quotient = |w: u64| splat((w << 32) / modulus);
    let quotients = weights.map(quotient);
    let correction_q = quotient(correction);
    let weights = weights.map(splat);
    let reciprocals = reciprocals.map(splat);
    let correction = splat(correction);
    let modulus = _mm256_set1_epi64x(modulus as i64);
    for ((x, y), z) in x
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(y.as_chunks::<4>().0)
        .zip(z.as_chunks::<4>().0)
    {
        let load =
            |v: &[u32; 4]| _mm256_cvtepu32_epi64(unsafe { _mm_loadu_si128(v.as_ptr().cast()) });
        let v = [load(x), load(y), load(z)];
        let dot = |factors: [__m256i; 3], bias| {
            (0..3).fold(bias, |acc, i| {
                _mm256_add_epi64(acc, _mm256_mul_epu32(v[i], factors[i]))
            })
        };
        let q = _mm256_srli_epi64::<33>(dot(reciprocals, _mm256_set1_epi64x(1 << 32)));
        // Σ v_i + q ≤ Σ (p_i - 1) + 2 < 2^32. Both dot products fit in u64,
        // and truncating the four quotients leaves a residue in [0, 2m).
        let high = _mm256_srli_epi64::<32>(dot(quotients, _mm256_mul_epu32(q, correction_q)));
        let low = dot(weights, _mm256_mul_epu32(q, correction));
        let value = _mm256_sub_epi64(low, _mm256_mul_epu32(high, modulus));
        let diff = _mm256_sub_epi64(value, modulus);
        let borrow = _mm256_cmpgt_epi64(_mm256_setzero_si256(), diff);
        let value = _mm256_blendv_epi8(diff, value, borrow);
        let packed = _mm256_permutevar8x32_epi32(value, _mm256_setr_epi32(0, 2, 4, 6, 0, 0, 0, 0));
        unsafe { _mm_storeu_si128(x.as_mut_ptr().cast(), _mm256_castsi256_si128(packed)) };
    }
    x.truncate(len);
    x
}

#[target_feature(enable = "avx2")]
pub fn transform_lanes_avx2<M, const NEGACYCLIC: bool, const STRIDE: usize>(
    a: &mut [MInt<M>],
    inverse: bool,
) where
    M: Montgomery32NttModulus,
{
    assert!(
        matches!(STRIDE, 1 | 4)
            && a.len() >= 64 * STRIDE
            && a.len().is_power_of_two()
            && M::MOD < LAZY_THRESHOLD
    );
    // SAFETY: each row has STRIDE complete blocks of eight coefficients.
    unsafe {
        if inverse {
            inverse_transform_blocks_avx2::<_, NEGACYCLIC, STRIDE>(a, M::N1);
        } else {
            ntt_blocks_avx2::<M, false, NEGACYCLIC, STRIDE>(
                a.as_mut_ptr().cast(),
                a.len() / 8,
                Some(a.len()),
                std::ptr::null_mut(),
                0,
            );
        }
    }
}

// SAFETY: a is a power-of-two NTT of at least 64 coefficients, with MOD < 2^30.
#[target_feature(enable = "avx2")]
pub unsafe fn double_blocks_avx2<M>(a: &mut [MInt<M>], monic: bool)
where
    M: Montgomery32NttModulus,
{
    super::finish_blocks::<M, true, false>(a);
    inverse_transform_blocks_avx2::<_, false, 1>(a, M::N1);
    if monic {
        a[0] -= MInt::<M>::from(2);
    }
    transform_lanes_avx2::<_, true, 1>(a, false);
    super::finish_blocks::<M, false, true>(a);
}

// SAFETY: p and q have the same power-of-two length >= 128, and MOD < 2^30.
#[target_feature(enable = "avx2")]
pub unsafe fn halve_blocks_avx2<M>(
    mut p: Vec<MInt<M>>,
    mut q: Vec<MInt<M>>,
    odd: bool,
    roots: &mut Vec<[MInt<M>; 2]>,
) -> (Vec<MInt<M>>, Vec<MInt<M>>)
where
    M: Montgomery32NttModulus,
{
    const TILE: usize = 32;
    let count = p.len() / 16;
    // Each adjacent pair of residues is taken modulo x^8 - w and x^8 + w.
    // After extracting a parity we interpolate the two halves with 1/(2w).
    if roots.len() < count {
        roots.clear();
        roots.reserve(count);
        roots.push([MInt::one(), MInt::from(2).inv()]);
        for j in 0..count.trailing_zeros() as usize {
            let phase = MInt::new_unchecked(M::INFO.root[j + 2]);
            let inverse = MInt::new_unchecked(M::INFO.inv_root[j + 2]);
            for i in 0..1 << j {
                let [x, y] = roots[i];
                roots.push([x * phase, y * inverse]);
            }
        }
    }
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_set1_epi32((M::MOD * 2) as i32);
    let r = _mm256_set1_epi32(M::R as i32);
    let a = p.as_mut_ptr().cast();
    let b = q.as_mut_ptr().cast();
    let shuffle = _mm256_setr_epi32(0, 2, 4, 6, 1, 3, 5, 7);
    let mut x = std::mem::MaybeUninit::<[__m256i; 4 * TILE + 1]>::uninit();
    let mut y = std::mem::MaybeUninit::<[__m256i; 4 * TILE]>::uninit();
    let x = x.as_mut_ptr().cast::<u32>();
    let y = y.as_mut_ptr().cast::<u32>();
    for start in (0..count).step_by(TILE) {
        let n = TILE.min(count - start);
        // An odd projection reads one extra (unused) word after the final row.
        x.add(32 * n).write(0);
        for i in 0..n {
            let w = roots[start + i][0].into_raw();
            for (j, weight) in [w, M::MOD - w].into_iter().enumerate() {
                let wrap = |z| {
                    montgomery_simd::montgomery_mul_256_fixed(
                        z,
                        _mm256_set1_epi32(weight as i32),
                        _mm256_set1_epi32(weight.wrapping_mul(M::R) as i32),
                        modulus,
                    )
                };
                let slot = i * 4 + j * 2;
                for (src, dst) in [(a, x), (b, y)] {
                    let f = load_block_avx2(src, (start + i) * 2 + j);
                    store_block_avx2(dst, slot, wrap(f));
                    store_block_avx2(dst, slot + 1, f);
                }
            }
        }
        for base in (0..n).step_by(2) {
            let mut numerator = [_mm256_setzero_si256(); 4];
            let mut denominator = numerator;
            // Each sum is <= 8 * (5p/4) * p. Including the Montgomery correction
            // it fits in u64 and the reduced value is below 7p/2.
            for l in 0..8 {
                for j in 0..4 {
                    let at = 32 * base + 16 * j + 8;
                    let z = _mm256_set1_epi32(*y.add(at + l) as i32);
                    let z = if l % 2 == 0 {
                        z
                    } else {
                        _mm256_sub_epi32(modulus, z)
                    };
                    let u = _mm256_loadu_si256(x.add(at + usize::from(odd) - l).cast());
                    let v = _mm256_loadu_si256(y.add(at - l).cast());
                    numerator[j] = _mm256_add_epi64(numerator[j], _mm256_mul_epu32(z, u));
                    denominator[j] = _mm256_add_epi64(denominator[j], _mm256_mul_epu32(z, v));
                }
            }
            for j in 0..2 {
                let i = start + base + j;
                let [pos, neg] = std::array::from_fn(|side| {
                    let k = 2 * j + side;
                    let t = reduce_sum_avx2(numerator[k], denominator[k], r, modulus);
                    normalize_avx2(t, modulus, modulus2)
                });
                let sum = montgomery_simd::add_mod_256(pos, neg, modulus);
                let mask = _mm256_srai_epi32::<31>(_mm256_slli_epi32::<31>(sum));
                let sum = _mm256_add_epi32(sum, _mm256_and_si256(mask, modulus));
                let diff = montgomery_simd::sub_mod_256(pos, neg, modulus);
                let inverse = _mm256_set1_epi32(roots[i][1].into_raw() as i32);
                let diff = montgomery_simd::montgomery_mul_256_canon(diff, inverse, r, modulus);
                let low = _mm256_permutevar8x32_epi32(_mm256_srli_epi32::<1>(sum), shuffle);
                let high = _mm256_permutevar8x32_epi32(diff, shuffle);
                store_block_avx2(a, i, _mm256_permute2x128_si256::<0x20>(low, high));
                store_block_avx2(b, i, _mm256_permute2x128_si256::<0x31>(low, high));
            }
        }
    }
    p.truncate(count * 8);
    q.truncate(count * 8);
    (p, q)
}

#[target_feature(enable = "avx2")]
pub unsafe fn reversion_product_avx2<M>(
    p: &mut [MInt<M>],
    q: &mut [MInt<M>],
    used: usize,
    width: usize,
) where
    M: Montgomery32NttModulus,
{
    let n = p.len() / 8;
    let a = p.as_mut_ptr().cast();
    let b = q.as_mut_ptr().cast();
    if width <= 8 {
        ntt_blocks_avx2::<M, false, false, 1>(a, n, Some(used), std::ptr::null_mut(), 0);
        let two = MInt::<M>::one() + MInt::one();
        if width < 8 {
            for (src, dst) in p.as_chunks::<8>().0.iter().zip(q.as_chunks_mut::<8>().0) {
                for i in 0..8 {
                    dst[i] = if i & width == 0 { -src[i] } else { src[i] };
                }
                dst[0] += two;
            }
        } else {
            for (src, dst) in p.as_chunks::<16>().0.iter().zip(q.as_chunks_mut::<16>().0) {
                for i in 0..16 {
                    dst[i] = -src[i ^ 8];
                }
                dst[0] += two;
                dst[8] += two;
            }
        }
    } else {
        ntt_blocks_avx2::<M, true, false, 1>(a, n, Some(used), b, width);
    }
    let a = p.as_mut_ptr().cast();
    convolve_8_avx2::<M>(a, q.as_ptr().cast(), n);
    inverse_transform_blocks_avx2::<_, false, 1>(p, M::N1);
}
