use super::montgomery_simd::transpose_eight;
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
    // The transform has n / STRIDE points. Each radix-four stage removes two bits.
    let odd = STRIDE.trailing_zeros() as usize % 2;
    let nn = n >> ((log_n ^ odd) & 1);
    let tile_len = n.min(64 >> odd);
    let mut stage_log = nn.ilog2() as usize;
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
    stage_log = max_stage_log.min(6 - odd);
    let mut tile = 0;
    while tile < n {
        let base = a.add(tile << 3);
        let mut group_len = 1usize << stage_log;
        let mut quarter = group_len >> 2;
        while quarter >= STRIDE.max(2) {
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
        // A leaf spans STRIDE blocks. Only single blocks need another butterfly.
        if STRIDE != 1 {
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
            stage_log = (((tile.trailing_zeros() as usize - odd) & !1) + odd).min(max_stage_log);
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
pub unsafe fn inverse_transform_blocks_avx2<M, const NEGACYCLIC: bool, const STRIDE: usize>(
    f: &mut [MInt<M>],
    scale: u32,
) where
    M: Montgomery32NttModulus,
{
    inverse_pair_avx2::<M, NEGACYCLIC, STRIDE, false, false>(f, scale, &mut [], 0);
}

// For PAIR, both buffers must have equal length and width must be a power
// of two between 8 and f.len()/16. The other cases use a single transform.
#[target_feature(enable = "avx2")]
pub unsafe fn inverse_pair_avx2<
    M,
    const NEGACYCLIC: bool,
    const STRIDE: usize,
    const PAIR: bool,
    const PARTIAL: bool,
>(
    f: &mut [MInt<M>],
    scale: u32,
    other: &mut [MInt<M>],
    width: usize,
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
    let odd = STRIDE.trailing_zeros() as usize % 2;
    let nn = n >> ((log_n ^ odd) & 1);
    let tile_len = n.min(64 >> odd);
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
        while stage_log <= max_stage_log && !(PARTIAL && group_len == n) {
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
                let apply = |base: *mut u32| {
                    if quarter == 1 {
                        intt_butterfly_avx2::<M, STRIDE>(base, 1, current, inv, false, false);
                    } else if wide {
                        intt_butterfly_avx512::<M, STRIDE>(
                            base, quarter, current, inv, first, last,
                        );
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
                };
                // The transpose of the forward fork joins either by swapping
                // adjacent frequency blocks or by changing signs after this stage.
                if PAIR && quarter * 8 <= width {
                    let second = other.as_mut_ptr().cast::<u32>().add((offset + i) << 3);
                    if quarter * 8 == width {
                        for r in 0..4 {
                            for j in 0..quarter {
                                let x = load_block_avx2(base, r * quarter + j);
                                let y = load_block_avx2(second, (r ^ 1) * quarter + j);
                                store_block_avx2(
                                    base,
                                    r * quarter + j,
                                    montgomery_simd::add_mod_256(x, y, modulus2),
                                );
                            }
                        }
                        apply(base);
                    } else {
                        apply(second);
                        apply(base);
                        if quarter * 16 == width {
                            for j in 0..quarter * 2 {
                                let x = load_block_avx2(base, j);
                                let y = load_block_avx2(second, j);
                                store_block_avx2(
                                    base,
                                    j,
                                    montgomery_simd::add_mod_256(x, y, modulus2),
                                );
                                let k = j + quarter * 2;
                                let x = load_block_avx2(base, k);
                                let y = load_block_avx2(second, k);
                                store_block_avx2(
                                    base,
                                    k,
                                    montgomery_simd::sub_mod_256(x, y, modulus2),
                                );
                            }
                        }
                    }
                } else {
                    apply(base);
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
    if nn != n && !PARTIAL {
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

// SAFETY: the slices have one common power-of-two length >= 64 and p < 2^30.
#[target_feature(enable = "avx2")]
pub unsafe fn multiply_pairs_avx2<M, const K: usize>(
    pair: [&[MInt<M>]; 2],
    matrix: [[&[MInt<M>]; 2]; K],
    mut out: [&mut [MInt<M>]; K],
) where
    M: Montgomery32NttModulus,
{
    let n = pair[0].len();
    let res = out.each_mut().map(|a| a.as_mut_ptr().cast::<u32>());
    let pair = pair.map(|a| a.as_ptr().cast::<u32>());
    let matrix = [0, 1].map(|z| matrix.map(|row| row[z].as_ptr().cast::<u32>()));
    let p = _mm256_set1_epi32(M::MOD as i32);
    let p2 = _mm256_add_epi32(p, p);
    let r = _mm256_set1_epi32(M::R.wrapping_neg() as i32);
    let mut root = M::N1;
    const TILE: usize = 32;
    for start in (0..n / 8).step_by(TILE) {
        let count = TILE.min(n / 8 - start);
        // Each block represents a polynomial modulo X^8 - rate. Prepend
        // its wrapped coefficients for both products and all output rows.
        let mut work = std::mem::MaybeUninit::<[__m256i; 4 * TILE + 1]>::uninit();
        let w = work.as_mut_ptr().cast::<u32>();
        // The last shifted load reads one extra, unused word.
        w.add(32 * count).write(0);
        for i in (0..count).step_by(4) {
            let u = M::mod_mul(root, M::INFO.root[2]);
            for (j, rate) in [root, M::MOD - root, u, M::MOD - u].into_iter().enumerate() {
                let a = _mm256_set1_epi32(rate as i32);
                let b = _mm256_set1_epi32(rate.wrapping_mul(M::R) as i32);
                for (z, src) in pair.into_iter().enumerate() {
                    let x = load_block_avx2(src, start + i + j);
                    let y = montgomery_simd::montgomery_mul_256_fixed(x, a, b, p);
                    let off = 4 * (i + j) + 2 * z;
                    store_block_avx2(w, off, shrink_avx2(y, p));
                    store_block_avx2(w, off + 1, x);
                }
            }
            root = M::mod_mul(
                root,
                M::INFO.rate3_packed[((start + i + 4) >> 2).trailing_zeros() as usize][1],
            );
        }
        for i in (0..count).step_by(2) {
            let mut ev = [[_mm256_setzero_si256(); K]; 2];
            let mut od = ev;
            for (z, column) in matrix.iter().enumerate() {
                for k in 0..8 {
                    for j in 0..2 {
                        let q = w.add((i + j) * 32 + 16 * z + 8 - k);
                        let x = _mm256_loadu_si256(q.cast());
                        let y = _mm256_loadu_si256(q.add(1).cast());
                        for t in 0..K {
                            let c =
                                _mm256_set1_epi32(*column[t].add((start + i + j) * 8 + k) as i32);
                            ev[j][t] = _mm256_add_epi64(ev[j][t], _mm256_mul_epu32(x, c));
                            od[j][t] = _mm256_add_epi64(od[j][t], _mm256_mul_epu32(y, c));
                        }
                    }
                }
            }
            for j in 0..2 {
                for t in 0..K {
                    let x = ev[j][t];
                    let y = od[j][t];
                    // Sixteen canonical products fit in u64, but adding the
                    // Montgomery correction can overflow. Subtract its high
                    // word instead, reducing the sum's high word (< 4p) first.
                    let a = _mm256_mul_epu32(_mm256_mul_epu32(x, r), p);
                    let b = _mm256_mul_epu32(_mm256_mul_epu32(y, r), p);
                    let hi = _mm256_blend_epi32::<170>(_mm256_srli_epi64::<32>(x), y);
                    let low = _mm256_blend_epi32::<170>(_mm256_srli_epi64::<32>(a), b);
                    let v = _mm256_sub_epi32(_mm256_add_epi32(normalize_avx2(hi, p, p2), p), low);
                    store_block_avx2(res[t], start + i + j, shrink_avx2(v, p));
                }
            }
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn convolve_8_avx2<M, const SYMMETRIC: bool>(f: *mut u32, g: *const u32, n: usize)
where
    M: Montgomery32NttModulus,
{
    const TILE: usize = 64;
    let mod_vec = _mm256_set1_epi32(M::MOD as i32);
    let mod2_vec = _mm256_set1_epi32(M::MOD.wrapping_add(M::MOD) as i32);
    let r_vec = _mm256_set1_epi32(M::R as i32);
    let mut root = M::N1;
    let mut inverse = M::N1;
    let wide = matches!(simd_backend(), SimdBackend::Avx512);
    for tile in (0..n).step_by(TILE) {
        let count = (n - tile).min(TILE);
        // At inverse roots the kernel coefficients reverse. The first two
        // tiles contain their own partners; later ones come in distinct pairs.
        let paired = SYMMETRIC && tile >= 2 * TILE;
        let mask = if paired {
            let log = tile.ilog2() as usize;
            let start = 1 << log;
            if tile & (start / 2) != 0 {
                continue;
            }
            if tile == start {
                root = M::INFO.root[log + 1];
                inverse = M::INFO.inv_root[log + 1];
            }
            start - 1
        } else {
            0
        };
        let mut work = std::mem::MaybeUninit::<[__m256i; 2 * TILE + 1]>::uninit();
        let work = work.as_mut_ptr().cast::<u32>();
        // The shifted load for the last leaf reads one unused word past the tile.
        work.add(16 * count).write(0);
        // Each pair of vectors stores the wrapped and unwrapped coefficients of one leaf.
        for group in (0..count).step_by(4) {
            let imag_root = M::mod_mul(root, M::INFO.root[2]);

            if SYMMETRIC {
                // For every pair of roots w,-w of the block variable x^8,
                // the missing blocks contribute reversed coefficients at
                // 1/w^2, weighted by 1/w. Form both K and w*K in the tile.
                let other = M::mod_mul(inverse, M::INFO.inv_root[2]);
                for (j, (w, iw)) in [(root, inverse), (imag_root, other)]
                    .into_iter()
                    .enumerate()
                {
                    let i = (tile + group) / 2 + j;
                    let opposite = if paired {
                        i ^ (mask / 2)
                    } else if i == 0 {
                        0
                    } else {
                        i ^ ((1 << i.ilog2()) - 1)
                    };
                    let x = load_block_avx2(g, i);
                    let y = _mm256_permutevar8x32_epi32(
                        load_block_avx2(g, opposite),
                        _mm256_setr_epi32(7, 6, 5, 4, 3, 2, 1, 0),
                    );
                    let u = montgomery_simd::montgomery_mul_256_canon(
                        y,
                        _mm256_set1_epi32(iw as i32),
                        r_vec,
                        mod_vec,
                    );
                    let v = montgomery_simd::montgomery_mul_256_canon(
                        x,
                        _mm256_set1_epi32(w as i32),
                        r_vec,
                        mod_vec,
                    );
                    let offset = 2 * (group + 2 * j);
                    store_block_avx2(work, offset, montgomery_simd::add_mod_256(v, y, mod_vec));
                    store_block_avx2(
                        work,
                        offset + 1,
                        montgomery_simd::add_mod_256(x, u, mod_vec),
                    );
                    store_block_avx2(
                        work,
                        offset + 2,
                        montgomery_simd::sub_mod_256(y, v, mod_vec),
                    );
                    store_block_avx2(
                        work,
                        offset + 3,
                        montgomery_simd::sub_mod_256(x, u, mod_vec),
                    );
                }
                inverse = M::mod_mul(
                    inverse,
                    M::INFO.inv_rate3_packed[((tile + group + 4) >> 2).trailing_zeros() as usize]
                        [1],
                );
            } else {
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
            }
            let rate = M::INFO.rate3_packed[((tile + group + 4) >> 2).trailing_zeros() as usize][1];
            root = M::mod_mul(root, rate);
        }
        let g = if SYMMETRIC { f.cast_const() } else { g };
        if paired {
            for j in 0..count {
                let i = tile + j;
                let k = i ^ mask;
                let mut even = [_mm256_setzero_si256(); 2];
                let mut odd = even;
                for side in 0..2 {
                    for l in 1 - side..9 - side {
                        let src = work.add(16 * j + l);
                        let x = _mm256_loadu_si256(src.cast());
                        let y = _mm256_loadu_si256(src.add(1).cast());
                        let off = if side == 0 { i * 8 + 8 - l } else { k * 8 + l };
                        let c = _mm256_set1_epi32(*f.add(off) as i32);
                        even[side] = _mm256_add_epi64(even[side], _mm256_mul_epu32(x, c));
                        odd[side] = _mm256_add_epi64(odd[side], _mm256_mul_epu32(y, c));
                    }
                }
                // Eight products below p² give REDC < 3p. The inverse
                // butterflies accept residues below 2p.
                let [x, y] = std::array::from_fn(|side| {
                    shrink_avx2(
                        reduce_sum_avx2(even[side], odd[side], r_vec, mod_vec),
                        mod2_vec,
                    )
                });
                store_block_avx2(f, i, x);
                store_block_avx2(
                    f,
                    k,
                    _mm256_permutevar8x32_epi32(y, _mm256_setr_epi32(7, 6, 5, 4, 3, 2, 1, 0)),
                );
            }
            continue;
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
    convolve_8_avx2::<M, false>(f, g, n);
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
    convolve_8_avx2::<M, false>(f.as_mut_ptr().cast(), scratch.as_ptr(), size / 8);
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

// SAFETY: q has power-of-two length >= 128, and MOD < 2^30.
// If NUMERATOR, p has the same length.
#[target_feature(enable = "avx2")]
pub unsafe fn halve_blocks_avx2<M, const NUMERATOR: bool>(
    mut p: Vec<MInt<M>>,
    mut q: Vec<MInt<M>>,
    odd: bool,
    roots: &mut Vec<[MInt<M>; 2]>,
) -> (Vec<MInt<M>>, Vec<MInt<M>>)
where
    M: Montgomery32NttModulus,
{
    const TILE: usize = 32;
    let count = q.len() / 16;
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
                for (src, dst) in [(a, x), (b, y)].into_iter().skip(usize::from(!NUMERATOR)) {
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
                    if NUMERATOR {
                        let u = _mm256_loadu_si256(x.add(at + usize::from(odd) - l).cast());
                        numerator[j] = _mm256_add_epi64(numerator[j], _mm256_mul_epu32(z, u));
                    }
                    let v = _mm256_loadu_si256(y.add(at - l).cast());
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
                if NUMERATOR {
                    store_block_avx2(a, i, _mm256_permute2x128_si256::<0x20>(low, high));
                }
                store_block_avx2(b, i, _mm256_permute2x128_si256::<0x31>(low, high));
            }
        }
    }
    p.truncate(count * 8);
    q.truncate(count * 8);
    (p, q)
}

// Requires the block transform for n = next_power_of_two(deg q), 2n within
// the transform limit, and start > 0.
#[target_feature(enable = "avx2")]
pub unsafe fn inverse_window_avx2<M>(
    q: &[MInt<M>],
    start: usize,
    n: usize,
    invert: impl FnOnce(Vec<MInt<M>>, usize) -> Vec<MInt<M>>,
) -> Vec<MInt<M>>
where
    M: Montgomery32NttModulus,
{
    let d = q.len() - 1;
    let mut last = start as u128 + n as u128 - 1;
    let mut spectrum = Convolve::<M>::transform(q.to_vec(), 2 * n);
    let mut lead = if d == n { q[d] } else { MInt::zero() };
    let mut levels = Vec::new();
    let mut roots = Vec::new();
    while last >= n as u128 {
        // Q_next(x²) = Q(x) Q(-x). Its leading term folds into the constant.
        let (_, next) =
            halve_blocks_avx2::<_, false>(Vec::new(), spectrum.clone(), false, &mut roots);
        levels.push((spectrum, usize::from(last & 1 == 0)));
        lead *= lead;
        last >>= 1;
        if last < n as u128 {
            spectrum = next;
            break;
        }
        spectrum = Convolve::<M>::double_halved(next);
        if d == n {
            for v in spectrum[n..].iter_mut().step_by(8) {
                *v -= lead + lead;
            }
        }
    }
    let mut q = Convolve::<M>::inverse_transform(spectrum, n);
    q[0] -= lead;
    let len = last as usize + 1;
    let mut window = invert(q, len);
    window.resize(n, MInt::zero());
    window.rotate_right(n - len);
    let mut window = Convolve::<M>::transform(window, n);
    const TILE: usize = 32;
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_set1_epi32((M::MOD * 2) as i32);
    let r = _mm256_set1_epi32(M::R as i32);
    let mut pairs = [_mm256_setzero_si256(); 4 * TILE + 1];
    let mut weights = [_mm256_setzero_si256(); TILE];
    let scale = MInt::from(2).inv().pow(levels.len());
    for (mut product, shift) in levels.into_iter().rev() {
        for (tile, group) in product.chunks_mut(16 * TILE).enumerate() {
            let count = group.len() / 16;
            let data = group.as_mut_ptr().cast::<u32>();
            // W(y) modulo y^4 ± w gives the four nonzero coefficients of
            // x^shift W(x²) modulo x^8 ± w. Keep them packed for the product.
            for (i, dst) in weights[..count].iter_mut().enumerate() {
                let at = tile * TILE + i;
                let w = roots[at][0].into_raw();
                let f = load_block_avx2(window.as_ptr().cast(), at);
                let high = _mm256_permute2x128_si256::<0x11>(f, f);
                let low = _mm256_permute2x128_si256::<0x00>(f, f);
                let rot = _mm256_blend_epi32::<0xf0>(
                    _mm256_set1_epi32(w as i32),
                    _mm256_set1_epi32((M::MOD - w) as i32),
                );
                let u = montgomery_simd::montgomery_mul_256_canon(high, rot, r, modulus);
                *dst = montgomery_simd::add_mod_256(low, u, modulus);
                for (j, v) in [w, M::MOD - w].into_iter().enumerate() {
                    let q = load_block_avx2(data, i * 2 + j);
                    let g = _mm256_blend_epi32::<0xaa>(q, _mm256_sub_epi32(modulus, q));
                    pairs[i * 4 + j * 2] = montgomery_simd::montgomery_mul_256_fixed(
                        g,
                        _mm256_set1_epi32(v as i32),
                        _mm256_set1_epi32(v.wrapping_mul(M::R) as i32),
                        modulus,
                    );
                    pairs[i * 4 + j * 2 + 1] = g;
                }
            }
            // n >= 64 is a power of two. Each tile has a multiple of four
            // residues and pairs has a spare vector for the last shifted load.
            // Four products <= (5p/4) p give REDC < 9p/4 including its correction.
            for start in (0..2 * count).step_by(4) {
                let mut even = [_mm256_setzero_si256(); 4];
                let mut odd = even;
                for j in 0..4 {
                    for i in 0..4 {
                        let src = pairs
                            .as_ptr()
                            .cast::<u32>()
                            .add((start + i) * 16 + 8 - shift - 2 * j);
                        let c = _mm256_set1_epi32(
                            *weights.as_ptr().cast::<i32>().add((start + i) * 4 + j),
                        );
                        let x = _mm256_loadu_si256(src.cast());
                        let y = _mm256_loadu_si256(src.add(1).cast());
                        even[i] = _mm256_add_epi64(even[i], _mm256_mul_epu32(c, x));
                        odd[i] = _mm256_add_epi64(odd[i], _mm256_mul_epu32(c, y));
                    }
                }
                for i in 0..4 {
                    let v = reduce_sum_avx2(even[i], odd[i], r, modulus);
                    store_block_avx2(data, start + i, normalize_avx2(v, modulus, modulus2));
                }
            }
        }
        // Subtracting residues modulo x^n ± 1 extracts twice the upper half.
        let (low, high) = product.split_at_mut(n);
        Convolve::<M>::transform_interleaved_negacyclic(high, 1, true);
        Convolve::<M>::transform_interleaved(high, 1, false);
        for ((x, y), z) in window.iter_mut().zip(low).zip(high) {
            *x = *y - *z;
        }
    }
    let mut result = Convolve::<M>::inverse_transform(window, d);
    for x in &mut result {
        *x *= scale;
    }
    result
}

#[inline]
#[target_feature(enable = "avx2")]
fn reflect_packed_avx2<M>(p: &[MInt<M>], q: &mut [MInt<M>], width: usize)
where
    M: Montgomery32NttModulus,
{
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
}

#[target_feature(enable = "avx2")]
pub unsafe fn reversion_product_avx2<M>(
    p: &mut Vec<MInt<M>>,
    q: &mut Vec<MInt<M>>,
    used: usize,
    width: usize,
    pair: &mut impl FnMut(&Vec<MInt<M>>, &Vec<MInt<M>>),
) where
    M: Montgomery32NttModulus,
{
    let n = p.len() / 8;
    let a = p.as_mut_ptr().cast();
    let b = q.as_mut_ptr().cast();
    if width <= 8 {
        ntt_blocks_avx2::<M, false, false, 1>(a, n, Some(used), std::ptr::null_mut(), 0);
        reflect_packed_avx2(p, q, width);
    } else {
        ntt_blocks_avx2::<M, true, false, 1>(a, n, Some(used), b, width);
    }
    pair(p, q);
    let a = p.as_mut_ptr().cast();
    convolve_8_avx2::<M, false>(a, q.as_ptr().cast(), n);
    inverse_transform_blocks_avx2::<_, false, 1>(p, M::N1);
}

// With t(i)=i(i-1)/2, K[i]=r^t(i-h+1) is symmetric about h-1/2.
// Extract coefficients 2h-1-i of the cyclic product with the weighted input.
#[target_feature(enable = "avx2")]
pub fn geometric_avx2<M>(
    mut data: Vec<MInt<M>>,
    a: MInt<M>,
    r: MInt<M>,
    count: usize,
    h: usize,
) -> Vec<MInt<M>>
where
    M: Montgomery32NttModulus,
{
    assert!(
        h.is_power_of_two()
            && h >= 128
            && h.ilog2() % 2 == 1
            && data.len() <= h
            && count <= h
            && M::MOD < LAZY_THRESHOLD
    );
    data.resize(h, MInt::zero());
    data.reserve(h);
    let mut kernel = Vec::<MInt<M>>::with_capacity(h);
    let step = r.pow(h - 1);
    let initial = r.pow((h - 1) * h / 2);
    let reverse = _mm256_setr_epi32(7, 6, 5, 4, 3, 2, 1, 0);
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_add_epi32(modulus, modulus);
    let red = _mm256_set1_epi32(M::R as i32);
    // SAFETY: every 32 terms fill two blocks at each end of the h-word
    // kernel. The first butterfly of the 2h transform only reads its low half.
    unsafe {
        let p = kernel.as_mut_ptr().cast::<u32>();
        chirp_avx2(h, initial, step.inv(), r, |i, v| {
            for j in 0..2 {
                let off = i / 16 + j;
                let x = shrink_avx2(v[2 * j], modulus);
                let y = shrink_avx2(v[2 * j + 1], modulus);
                store_block_avx2(p, off, x);
                store_block_avx2(p, h / 8 - 1 - off, _mm256_permutevar8x32_epi32(y, reverse));
            }
        });
        kernel.set_len(h);
        ntt_blocks_avx2::<M, false, false, 1>(p, h / 8, Some(h), std::ptr::null_mut(), 0);
        let q = data.as_mut_ptr().cast::<u32>();
        chirp_avx2(h, initial.inv(), a * step, r.inv(), |i, v| {
            for (j, &y) in v.iter().enumerate() {
                let x = load_block_avx2(q, i / 8 + j);
                store_block_avx2(
                    q,
                    i / 8 + j,
                    montgomery_simd::montgomery_mul_256_canon(x, y, red, modulus),
                );
            }
        });
        ntt_blocks_avx2::<M, false, false, 1>(q, h / 4, Some(h), std::ptr::null_mut(), 0);
        data.set_len(2 * h);
        convolve_8_avx2::<M, true>(q, p, h / 4);
        inverse_pair_avx2::<M, false, 1, false, true>(&mut data, M::N1, &mut [], 0);
        let q = data.as_ptr().cast::<u32>();
        chirp_avx2(count, MInt::one(), step, r.inv(), |i, v| {
            for (j, &z) in v.iter().enumerate() {
                let k = h / 8 - 1 - i / 8 - j;
                let x = load_block_avx2(q, k);
                let y = load_block_avx2(q, h / 8 + k);
                let x = montgomery_simd::sub_mod_256(x, y, modulus2);
                let x = _mm256_permutevar8x32_epi32(x, reverse);
                store_block_avx2(
                    p,
                    i / 8 + j,
                    montgomery_simd::montgomery_mul_256_canon(x, z, red, modulus),
                );
            }
        });
    }
    kernel.truncate(count);
    kernel
}

// At width w, rows hold A(x,y) in Q=y^w+x A, evaluated at y^w=1.
// Retain them and interpolate only the missing rows y^w=-1. In the
// transpose these rows contribute with the opposite sign.
// The input values are already at width 2^first.
// BUILD without SAVE returns the final norm instead of the transform table.
#[target_feature(enable = "avx2")]
pub fn substitution_avx2<M, const TRANSPOSE: bool, const BUILD: bool, const SAVE: bool>(
    mut values: Vec<MInt<M>>,
    table: Option<&[MInt<M>]>,
    first: usize,
) -> Vec<MInt<M>>
where
    M: Montgomery32NttModulus,
{
    assert_eq!(BUILD, table.is_none());
    assert!(!SAVE || BUILD);
    assert!(first == 0 || BUILD && !SAVE && first <= 4);
    let n = values.len();
    assert!(n.is_power_of_two() && n >= 128 && (!TRANSPOSE || !BUILD) && M::MOD < LAZY_THRESHOLD);
    let levels = n.ilog2() as usize - 4;
    let split = levels.saturating_sub(5);
    // Four packed levels of 2n, then 4n per long level, 2n per
    // short level, and one final column of n instead of 2n.
    let len = 2 * n * (levels + split) + 7 * n;
    if let Some(x) = table {
        assert_eq!(x.len(), len);
    }
    let wide = matches!(simd_backend(), SimdBackend::Avx512);
    let mut saved = Vec::<MInt<M>>::with_capacity(if SAVE { len } else { 0 });
    // SAFETY: the first 2n words hold the rows, then n words of scratch
    // and n of roots. No operation grows the vector past 2n. A batch reads
    // eight rows before overwriting them, in reverse order when expanding.
    unsafe {
        values.reserve(3 * n);
        let buf = values.as_mut_ptr().add(2 * n);
        let factors = buf.add(n).cast::<[u32; 2]>();
        factors.write_bytes(0, n / 2);
        let (fr, ir) = std::slice::from_raw_parts_mut(factors, n / 2).split_at_mut(n / 4);
        for (v, powers) in [(&mut *fr, &M::INFO.root), (&mut *ir, &M::INFO.inv_root)] {
            let unit = |x: u32| [M::reduce(x as u64), x.wrapping_mul(M::R)];
            v[0] = unit(M::N1);
            // Each half of the bit-reversed table differs by one fixed root.
            for log in 0..v.len().ilog2() as usize {
                let w = M::mod_mul(powers[log + 2], M::N2);
                let (l, r) = v.split_at_mut(1 << log);
                for (&[x, _], y) in l.iter().zip(r) {
                    *y = unit(M::mod_mul(x, w));
                }
            }
        }
        let roots = [&*fr, &*ir];
        if TRANSPOSE {
            // For Q=y^(n/2)+xU+O(x²) only the upper half of vU contributes.
            std::ptr::copy_nonoverlapping(values.as_ptr(), buf, n / 2);
            let lo = std::slice::from_raw_parts(buf, n / 2);
            transform_blocks_avx2(&mut values, n);
            convolve_8_avx2::<M, false>(
                values.as_mut_ptr().cast(),
                table.unwrap().as_ptr().add(len - n).cast(),
                n / 8,
            );
            inverse_transform_blocks_avx2::<M, false, 1>(&mut values, M::N1);
            let p = values.as_mut_ptr();
            for (i, &x) in lo.iter().enumerate() {
                let z = *p.add(n / 2 + i);
                *p.add(2 * i) = x + x;
                *p.add(2 * i + 1) = -(z + z);
            }
            transform_rows::<M, false, false>(&mut values, 2, wide, std::ptr::null_mut(), roots);
        } else {
            packed_levels::<M, BUILD, false, SAVE>(&mut values, &mut saved, table, fr, first);
            if BUILD {
                values[0] -= MInt::one();
            }
            let src = values.as_ptr().cast::<u32>();
            let dst = buf.cast::<u32>();
            for i in [0, 8] {
                for j in (0..n / 16).step_by(8) {
                    transpose_eight(src.add(16 * j + i), 16, dst.add(i * n / 16 + j), n / 16);
                }
            }
            std::ptr::copy_nonoverlapping(buf, values.as_mut_ptr(), n);
            transform_rows::<M, false, false>(
                &mut values,
                n / 16,
                wide,
                std::ptr::null_mut(),
                roots,
            );
        }
        for i in 0..levels - 1 {
            let level = if TRANSPOSE { levels - 2 - i } else { i };
            let start = 2 * n * (4 + level + level.min(split));
            let layer = table.map(|t| &t[start..]);
            let width = 16 << level;
            let h = n / width;
            // In the transpose retain eight consecutive frequencies per
            // vector between long levels. Only the upper rows need a shift.
            let packed = TRANSPOSE && h >= 64 && h < n / 16;
            let a = if TRANSPOSE { h / 2 } else { h };
            let b = if TRANSPOSE { h } else { h / 2 };
            if !TRANSPOSE {
                values.extend_from_within(..);
                transform_rows::<M, true, false>(
                    &mut values[n..],
                    h,
                    wide,
                    std::ptr::null_mut(),
                    roots,
                );
            }
            // The input and output share n words: 16h <= n. Expansion
            // starts halfway into the buffer, so unread blocks stay ahead.
            let temp = if TRANSPOSE { buf.add(8 * b) } else { buf };
            let modulus = _mm256_set1_epi32(M::MOD as i32);
            let modulus2 = _mm256_add_epi32(modulus, modulus);
            for offset in (0..2 * width).step_by(8) {
                let row = if TRANSPOSE {
                    2 * width - 8 - offset
                } else {
                    offset
                };
                let src = values.as_ptr().add(row * a);
                let block = row * h * if h <= 32 { 1 } else { 2 };
                let input = if SAVE {
                    saved.as_mut_ptr().add(start + block)
                } else {
                    temp
                };
                if h <= 32 {
                    let dst = values.as_mut_ptr().add(row * b);
                    let q = layer.map(|t| &t[block..]);
                    let neg = row >= width;
                    if h == 4 {
                        short_rows_avx2::<M, 4, TRANSPOSE, BUILD, SAVE>(src, dst, input, q, neg);
                    } else if h == 8 {
                        short_rows_avx2::<M, 8, TRANSPOSE, BUILD, SAVE>(src, dst, input, q, neg);
                    } else if h == 16 {
                        short_rows_avx2::<M, 16, TRANSPOSE, BUILD, SAVE>(src, dst, input, q, neg);
                    } else {
                        short_rows_avx2::<M, 32, TRANSPOSE, BUILD, SAVE>(src, dst, input, q, neg);
                    }
                    continue;
                }
                let shift = usize::from(!TRANSPOSE);
                if TRANSPOSE && a >= 64 {
                    std::ptr::copy_nonoverlapping(src, input, 8 * a);
                } else {
                    for i in (0..a).step_by(8) {
                        transpose_eight(src.add(i).cast(), a, input.add(8 * (i + shift)).cast(), 8);
                    }
                }
                // Only multiplication by the constant sees the omitted x^h.
                let extra = if TRANSPOSE {
                    _mm256_setzero_si256()
                } else {
                    let sign = if row < width {
                        MInt::one()
                    } else {
                        -MInt::one()
                    };
                    let c = if BUILD { sign } else { MInt::zero() };
                    input.cast::<[MInt<M>; 8]>().write([c; 8]);
                    load_block_avx2(input.cast(), a)
                };
                if TRANSPOSE {
                    ntt_blocks_avx2::<M, false, false, 4>(
                        input.cast(),
                        2 * a,
                        Some(8 * a),
                        std::ptr::null_mut(),
                        0,
                    );
                } else {
                    ntt_blocks_avx2::<M, false, false, 8>(
                        input.cast(),
                        2 * a,
                        Some(8 * a),
                        std::ptr::null_mut(),
                        0,
                    );
                }
                let add = |x, y| montgomery_simd::add_mod_256(x, y, modulus2);
                let f = input.cast_const().cast();
                let g = layer.map_or(f, |t| t.as_ptr().add(block).cast());
                let d = buf.cast();
                for i in 0..h / 4 {
                    let [w, t] = fr[i / 2];
                    let (w, t) = if i % 2 == 0 { (w, t) } else { (M::MOD - w, !t) };
                    let times = |x| {
                        shrink_avx2(
                            shoup_mul_256(
                                x,
                                _mm256_set1_epi32(w as i32),
                                _mm256_set1_epi32(t as i32),
                                modulus,
                            ),
                            modulus,
                        )
                    };
                    let c = std::array::from_fn(|j| load_block_avx2(g, 8 * i + j));
                    let data = if BUILD {
                        if SAVE {
                            for j in [1, 3, 5, 7] {
                                store_block_avx2(
                                    input.cast(),
                                    8 * i + j,
                                    _mm256_sub_epi32(modulus, c[j]),
                                );
                            }
                        }
                        let z = std::array::from_fn(|j| times(c[j]));
                        norm_product::<M, 0, true, false>(c, c, z)
                    } else {
                        let x = std::array::from_fn(|j| {
                            if TRANSPOSE {
                                if j % 2 == 0 {
                                    load_block_avx2(f, 4 * i + j / 2)
                                } else {
                                    _mm256_setzero_si256()
                                }
                            } else {
                                load_block_avx2(f, 8 * i + j)
                            }
                        });
                        let z = std::array::from_fn(|j| times(x[j]));
                        norm_product::<M, 0, false, TRANSPOSE>(c, x, z)
                    };
                    let len = if TRANSPOSE { 8 } else { 4 };
                    for (j, &x) in data[..len].iter().enumerate() {
                        store_block_avx2(d, len * i + j, x);
                    }
                }
                let out = std::slice::from_raw_parts_mut(buf, 16 * b);
                if TRANSPOSE {
                    inverse_pair_avx2::<M, false, 8, false, true>(out, M::N1, &mut [], 0);
                } else {
                    inverse_pair_avx2::<M, false, 4, false, true>(out, M::N1, &mut [], 0);
                }
                let dst = values.as_mut_ptr().add(row * b);
                let direct = packed && row < width;
                let q = out.as_mut_ptr().cast();
                let dest = if direct { dst.cast() } else { q };
                let sub = |x, y| montgomery_simd::sub_mod_256(x, y, modulus2);
                let sh = |x| shrink_avx2(x, modulus);
                if h.ilog2() % 2 == 1 {
                    if !TRANSPOSE {
                        let v = sh(sub(load_block_avx2(q, 0), load_block_avx2(q, b)));
                        store_block_avx2(q, b, v);
                    }
                    for j in shift..b {
                        let v = sh(add(load_block_avx2(q, j), load_block_avx2(q, b + j)));
                        store_block_avx2(dest, j, v);
                    }
                } else {
                    let t = b / 2;
                    let w = M::INFO.root[2];
                    let imag = _mm256_set1_epi32(M::reduce(w as u64) as i32);
                    let ir = _mm256_set1_epi32(w.wrapping_mul(M::R) as i32);
                    let ix = |x| shoup_mul_256(x, imag, ir, modulus);
                    if !TRANSPOSE {
                        let hi = add(load_block_avx2(q, 2 * t), load_block_avx2(q, 3 * t));
                        let lo = add(load_block_avx2(q, 0), load_block_avx2(q, t));
                        let x = ix(lazy_sub_avx2(
                            load_block_avx2(q, 3 * t),
                            load_block_avx2(q, 2 * t),
                            modulus2,
                        ));
                        let y = sub(load_block_avx2(q, 0), load_block_avx2(q, t));
                        store_block_avx2(q, 2 * t, sh(sub(lo, hi)));
                        store_block_avx2(q, t, sh(add(y, x)));
                    }
                    for j in shift..t {
                        let a = load_block_avx2(q, j);
                        let b = load_block_avx2(q, j + t);
                        let c = load_block_avx2(q, j + 2 * t);
                        let d = load_block_avx2(q, j + 3 * t);
                        let x = ix(lazy_sub_avx2(d, c, modulus2));
                        store_block_avx2(dest, j, sh(add(add(a, b), add(c, d))));
                        store_block_avx2(dest, j + t, sh(add(sub(a, b), x)));
                    }
                }
                if !TRANSPOSE {
                    let d = out.as_mut_ptr().cast();
                    let x = load_block_avx2(d, b);
                    let y = _mm256_add_epi32(extra, extra);
                    let z = if row < width {
                        _mm256_add_epi32(x, y)
                    } else {
                        lazy_sub_avx2(x, y, modulus2)
                    };
                    store_block_avx2(d, b, normalize_avx2(z, modulus, modulus2));
                }
                if direct {
                    continue;
                }
                for i in (0..b).step_by(8) {
                    transpose_eight(
                        out.as_ptr().add(8 * (i + shift)).cast(),
                        8,
                        dst.add(i).cast(),
                        b,
                    );
                }
            }
            if TRANSPOSE {
                values.set_len(2 * n);
                let (lo, hi) = values.split_at_mut(n);
                transform_rows::<M, true, true>(hi, h, wide, lo.as_mut_ptr().cast(), roots);
            }
            values.truncate(n);
        }
        if TRANSPOSE {
            transform_rows::<M, false, true>(
                &mut values,
                n / 16,
                wide,
                std::ptr::null_mut(),
                roots,
            );
            let src = values.as_ptr().cast::<u32>();
            let dst = buf.cast::<u32>();
            for i in [0, 8] {
                for j in (0..n / 16).step_by(8) {
                    transpose_eight(src.add(i * n / 16 + j), n / 16, dst.add(16 * j + i), 16);
                }
            }
            std::ptr::copy_nonoverlapping(buf, values.as_mut_ptr(), n);
            packed_levels::<M, false, true, false>(&mut values, &mut saved, table, fr, 0);
        } else {
            if SAVE {
                for i in 0..n / 2 {
                    values[i] = values[2 * i];
                }
                values.truncate(n / 2);
                super::finish_blocks::<M, true, false>(&mut values);
                inverse_transform_blocks_avx2::<M, false, 1>(&mut values, M::N1);
            } else {
                transform_rows::<M, false, true>(&mut values, 2, wide, std::ptr::null_mut(), roots);
                for i in 0..n / 2 {
                    *buf.add(i) = values[2 * i + 1];
                    values[i] = values[2 * i];
                }
                values.truncate(n / 2);
            }
            transform_blocks_avx2(&mut values, n);
            if SAVE {
                std::ptr::copy_nonoverlapping(values.as_ptr(), saved.as_mut_ptr().add(len - n), n);
                saved.set_len(len);
                return saved;
            }
            multiply_blocks_avx2(&mut values, table.map(|t| &t[len - n..]));
            if BUILD {
                // For Q = y^(n/2) + x A + x² B, the last norm gives
                // 1 - A² + 2 y^(n/2) B modulo y^n in the packed representation.
                inverse_transform_blocks_avx2::<M, false, 1>(&mut values, M::MOD - M::N1);
                values[0] += MInt::one();
                for i in 0..n / 2 {
                    let y = *buf.add(i);
                    values[n / 2 + i] += y + y;
                }
            } else {
                inverse_transform_blocks_avx2::<M, false, 1>(&mut values, M::N1);
                for i in 0..n / 2 {
                    values[n / 2 + i] -= *buf.add(i);
                }
                for x in &mut values {
                    *x = -(*x + *x);
                }
            }
        }
    }
    values
}

// Widths 1, 2 and 4 reflect within each block. Width 8 swaps paired roots.
// The differential and its transpose use the saved forward transform.
// Reversion can overwrite each transform with its norm.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn packed_levels<M, const BUILD: bool, const TRANSPOSE: bool, const SAVE: bool>(
    v: &mut Vec<MInt<M>>,
    saved: &mut Vec<MInt<M>>,
    table: Option<&[MInt<M>]>,
    roots: &[[u32; 2]],
    first: usize,
) where
    M: Montgomery32NttModulus,
{
    let n = v.len();
    for i in first..4 {
        let level = if TRANSPOSE { 3 - i } else { i };
        let offset = level * 2 * n;
        let a = v.as_mut_ptr();
        let dst = if SAVE {
            let dst = saved.as_mut_ptr().add(offset);
            std::ptr::copy_nonoverlapping(a, dst, n);
            dst
        } else {
            a
        };
        ntt_blocks_avx2::<M, false, false, 1>(dst.cast(), n / 4, Some(n), std::ptr::null_mut(), 0);
        let p = table
            .map_or(dst.cast_const(), |t| t.as_ptr().add(offset))
            .cast();
        match level {
            0 => packed_product::<M, 1, BUILD, TRANSPOSE>(p, a.cast(), n / 4, roots),
            1 => packed_product::<M, 2, BUILD, TRANSPOSE>(p, a.cast(), n / 4, roots),
            2 => packed_product::<M, 4, BUILD, TRANSPOSE>(p, a.cast(), n / 4, roots),
            _ => packed_product::<M, 8, BUILD, TRANSPOSE>(p, a.cast(), n / 4, roots),
        }
        v.set_len(2 * n);
        inverse_transform_blocks_avx2::<M, false, 1>(v, M::N1);
        v.truncate(n);
    }
}

// In R[x]/(x^8-w), wrapped terms use z[i] = w*v[i]. For the packed
// levels s(i) changes sign every WIDTH coefficients. Only equal signs
// survive in p*s(p) and its differential. The transpose uses s(k)-s(j).
// At WIDTH=0 use Q(x)Q(-x) and keep just the even coefficients.
#[inline]
#[target_feature(enable = "avx2")]
fn norm_product<M, const WIDTH: usize, const BUILD: bool, const TRANSPOSE: bool>(
    p: [__m256i; 8],
    v: [__m256i; 8],
    z: [__m256i; 8],
) -> [__m256i; 8]
where
    M: Montgomery32NttModulus,
{
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_add_epi32(modulus, modulus);
    let red = _mm256_set1_epi32(M::R as i32);
    let add = |x, y| montgomery_simd::add_mod_256(x, y, modulus2);
    let term = |k: usize| {
        let mut even = _mm256_setzero_si256();
        let mut odd = even;
        macro_rules! pair {
            ($i:literal) => {{
                let i = $i;
                let j = (k + 8 - i) & 7;
                let include = if WIDTH == 0 {
                    (!TRANSPOSE || i % 2 == 0) && (!BUILD || i >= j)
                } else if TRANSPOSE {
                    (k ^ j) & WIDTH != 0
                } else {
                    (i ^ j) & WIDTH == 0 && (!BUILD || i <= j)
                };
                if include {
                    let mut x = if i > k { z[i] } else { v[i] };
                    if BUILD && i != j {
                        x = _mm256_add_epi32(x, x);
                    }
                    let negate = if WIDTH == 0 {
                        BUILD && j % 2 == 1
                    } else {
                        j & WIDTH == 0
                    };
                    let y = if negate {
                        _mm256_sub_epi32(modulus, p[j])
                    } else {
                        p[j]
                    };
                    let hi = |a| _mm256_srli_epi64::<32>(a);
                    even = _mm256_add_epi64(even, _mm256_mul_epu32(x, y));
                    odd = _mm256_add_epi64(odd, _mm256_mul_epu32(hi(x), hi(y)));
                }
            }};
        }
        pair!(0);
        pair!(1);
        pair!(2);
        pair!(3);
        pair!(4);
        pair!(5);
        pair!(6);
        pair!(7);
        // At most eight p² terms counting doubled pairs twice. REDC
        // gives <3p, or <2p for the four-term transpose.
        let sum = reduce_sum_avx2(even, odd, red, modulus);
        let sum = if TRANSPOSE {
            sum
        } else {
            shrink_avx2(sum, modulus2)
        };
        if WIDTH == 8 {
            sum
        } else if WIDTH == 0 {
            if BUILD || TRANSPOSE {
                sum
            } else {
                add(sum, sum)
            }
        } else if BUILD {
            add(sum, _mm256_add_epi32(v[k], v[k]))
        } else {
            let v = add(sum, v[k]);
            add(v, v)
        }
    };
    let mut out = [_mm256_setzero_si256(); 8];
    macro_rules! terms {
        ($($k:literal),*) => {
            $(if WIDTH != 0 || TRANSPOSE || $k % 2 == 0 {
                out[if WIDTH == 0 && !TRANSPOSE { $k / 2 } else { $k }] = term($k);
            })*
        };
    }
    terms!(0, 1, 2, 3, 4, 5, 6, 7);
    out
}

// p and v contain n transformed blocks, n is a multiple of eight, roots has n/2 pairs.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn packed_product<M, const WIDTH: usize, const BUILD: bool, const TRANSPOSE: bool>(
    p: *const u32,
    v: *mut u32,
    n: usize,
    roots: &[[u32; 2]],
) where
    M: Montgomery32NttModulus,
{
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    for i in (0..n).step_by(8) {
        let mut a = [_mm256_setzero_si256(); 8];
        let mut b = a;
        let q = v.add(i * 8);
        transpose_eight(p.add(i * 8), 8, a.as_mut_ptr().cast(), 8);
        if BUILD {
            b = a;
        } else {
            transpose_eight(q, 8, b.as_mut_ptr().cast(), 8);
        }
        // Each adjacent pair shares a Shoup factor and has opposite signs.
        let pairs = _mm256_loadu_si256(roots.as_ptr().add(i / 2).cast());
        let w = _mm256_shuffle_epi32::<0xa0>(pairs);
        let t = _mm256_shuffle_epi32::<0xf5>(pairs);
        let times = |v| {
            let x = shrink_avx2(shoup_mul_256(v, w, t, modulus), modulus);
            _mm256_blend_epi32::<0xaa>(x, _mm256_sub_epi32(modulus, x))
        };
        let c = if WIDTH == 8 {
            // For x^8 = w the reflection is w -> -w. In the transpose
            // wrapped products reverse sign again because they contain w.
            let other = |x| _mm256_shuffle_epi32::<0xb1>(x);
            let x = std::array::from_fn(|j| {
                if TRANSPOSE {
                    montgomery_simd::sub_mod_256(b[j], other(b[j]), modulus)
                } else {
                    b[j]
                }
            });
            let z = std::array::from_fn(|j| {
                let v = if TRANSPOSE {
                    montgomery_simd::add_mod_256(b[j], other(b[j]), modulus)
                } else {
                    b[j]
                };
                times(v)
            });
            let reflected = a.map(other);
            let mut t = norm_product::<M, 8, false, false>(reflected, x, z);
            let m2 = _mm256_add_epi32(modulus, modulus);
            if !BUILD && !TRANSPOSE {
                let v = b.map(other);
                let rhs = norm_product::<M, 8, false, false>(a, v, v.map(times));
                for (x, y) in t.iter_mut().zip(rhs) {
                    *x = montgomery_simd::add_mod_256(*x, y, m2);
                }
            }
            std::array::from_fn(|j| {
                montgomery_simd::add_mod_256(t[j], _mm256_add_epi32(b[j], b[j]), m2)
            })
        } else {
            let z = std::array::from_fn(|j| times(b[j]));
            norm_product::<M, WIDTH, BUILD, TRANSPOSE>(a, b, z)
        };
        transpose_eight(c.as_ptr().cast(), 8, q, 8);
    }
}

// H is a power of two from 4 to 32. src and dst span eight rows, H to H/2 or vice versa.
// SAVE writes 8*H reflected coefficients to buf. The differential reads them from q.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn short_rows_avx2<
    M,
    const H: usize,
    const TRANSPOSE: bool,
    const BUILD: bool,
    const SAVE: bool,
>(
    src: *const MInt<M>,
    dst: *mut MInt<M>,
    buf: *mut MInt<M>,
    q: Option<&[MInt<M>]>,
    negative: bool,
) where
    M: Montgomery32NttModulus,
{
    let a = if TRANSPOSE { H / 2 } else { H };
    let b = if TRANSPOSE { H } else { H / 2 };
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_add_epi32(modulus, modulus);
    let red = _mm256_set1_epi32(M::R as i32);
    let zero = _mm256_setzero_si256();
    let mut x = [zero; H];
    let mut y = [zero; H];
    let mut out = [zero; H];
    // Two 4 x 4 transposes in parallel, one on each half of a register.
    let four = |[a, b, c, d]: [__m256i; 4]| {
        let x = _mm256_unpacklo_epi32(a, b);
        let y = _mm256_unpackhi_epi32(a, b);
        let z = _mm256_unpacklo_epi32(c, d);
        let w = _mm256_unpackhi_epi32(c, d);
        [
            _mm256_unpacklo_epi64(x, z),
            _mm256_unpackhi_epi64(x, z),
            _mm256_unpacklo_epi64(y, w),
            _mm256_unpackhi_epi64(y, w),
        ]
    };
    if a == 2 {
        let [s, t] =
            [0, 1].map(|i| _mm256_permute4x64_epi64::<0xd8>(load_block_avx2(src.cast(), i)));
        let lo = _mm256_unpacklo_epi32(s, t);
        let hi = _mm256_unpackhi_epi32(s, t);
        x[0] = _mm256_unpacklo_epi32(lo, hi);
        x[1] = _mm256_unpackhi_epi32(lo, hi);
    } else if a == 4 {
        let v = four(std::array::from_fn(|i| load_block_avx2(src.cast(), i)));
        for (dst, v) in x.iter_mut().zip(v) {
            *dst = if H == 8 {
                _mm256_permutevar8x32_epi32(v, _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7))
            } else {
                v
            };
        }
    } else {
        for i in (0..a).step_by(8) {
            transpose_eight(src.add(i).cast(), a, x.as_mut_ptr().add(i).cast(), 8);
        }
    }
    for i in 0..H {
        y[i] = if !BUILD {
            load_block_avx2(q.unwrap().as_ptr().cast(), i)
        } else {
            let v = if i % 2 == 0 {
                _mm256_sub_epi32(modulus, x[i])
            } else {
                x[i]
            };
            if SAVE {
                store_block_avx2(buf.cast(), i, v);
            }
            v
        };
    }
    let sign = |v| {
        if negative {
            montgomery_simd::sub_mod_256(zero, v, modulus)
        } else {
            v
        }
    };
    let add = |v, w| montgomery_simd::add_mod_256(v, w, modulus);
    let term = |j: usize| {
        let len = if BUILD {
            j + 1
        } else if TRANSPOSE {
            j.div_ceil(2)
        } else {
            2 * j + 1
        };
        let group = if BUILD { 4 } else { 8 };
        let mut sum = zero;
        // Count symmetric off-diagonal terms twice. Eight products of at most p² keep REDC below 3p.
        for start in (0..len).step_by(group) {
            let mut even = zero;
            let mut odd = zero;
            for k in start..(start + group).min(len) {
                let v = if BUILD && k != j {
                    _mm256_add_epi32(x[k], x[k])
                } else {
                    x[k]
                };
                let w = if TRANSPOSE {
                    y[j - 2 * k - 1]
                } else {
                    y[2 * j - k]
                };
                even = _mm256_add_epi64(even, _mm256_mul_epu32(v, w));
                let hi = |a| _mm256_srli_epi64::<32>(a);
                odd = _mm256_add_epi64(odd, _mm256_mul_epu32(hi(v), hi(w)));
            }
            let v = reduce_sum_avx2(even, odd, red, modulus);
            sum = add(sum, normalize_avx2(v, modulus, modulus2));
        }
        if TRANSPOSE {
            if j.is_multiple_of(2) {
                add(sum, sign(x[j / 2]))
            } else {
                sum
            }
        } else {
            let v = sign(x[2 * j + 1]);
            add(add(v, v), if BUILD { sum } else { add(sum, sum) })
        }
    };
    // When saving the table, the highest coefficient stays highest at
    // every later level and never reaches the final first column.
    // Keep dot product indices constant.
    macro_rules! terms {
        ($($j:literal),*) => {
            $(if $j < b && (!SAVE || $j + 1 < b) { out[$j] = term($j); })*
        };
    }
    terms!(
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31
    );
    if b == 2 {
        let lo = _mm256_unpacklo_epi32(out[0], out[1]);
        let hi = _mm256_unpackhi_epi32(out[0], out[1]);
        for (i, v) in [lo, hi].into_iter().enumerate() {
            store_block_avx2(dst.cast(), i, _mm256_permute4x64_epi64::<0xd8>(v));
        }
    } else if b == 4 {
        let v = four(std::array::from_fn(|j| {
            if H == 8 {
                _mm256_permutevar8x32_epi32(out[j], _mm256_setr_epi32(0, 2, 4, 6, 1, 3, 5, 7))
            } else {
                out[j]
            }
        }));
        for (i, x) in v.into_iter().enumerate() {
            store_block_avx2(dst.cast(), i, x);
        }
    } else {
        for i in (0..b).step_by(8) {
            transpose_eight(out.as_ptr().add(i).cast(), 8, dst.add(i).cast(), b);
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn chirp_avx2<M>(
    len: usize,
    value: MInt<M>,
    step: MInt<M>,
    ratio: MInt<M>,
    emit: impl FnMut(usize, &[__m256i; 4]),
) where
    M: Montgomery32NttModulus,
{
    let (values, jumps, stride) = chirp_seeds(value, step, ratio);
    // SAFETY: MInt<M> is transparent over u32, and 32 words fill four vectors.
    let v = unsafe { std::mem::transmute::<[MInt<M>; 32], [__m256i; 4]>(values) };
    let u = unsafe { std::mem::transmute::<[MInt<M>; 32], [__m256i; 4]>(jumps) };
    chirp_vectors(
        len,
        v,
        u,
        stride.into_raw(),
        montgomery_simd::Montgomery::new(M::MOD),
        emit,
    );
}

#[inline]
#[target_feature(enable = "avx2")]
fn chirp_vectors(
    len: usize,
    mut v: [__m256i; 4],
    mut u: [__m256i; 4],
    stride: u32,
    m: montgomery_simd::Montgomery,
    mut emit: impl FnMut(usize, &[__m256i; 4]),
) -> [__m256i; 4] {
    let modulus = _mm256_set1_epi32(m.modulus as i32);
    let red = _mm256_set1_epi32(m.neg_inverse as i32);
    let factor = _mm256_set1_epi32(m.multiply(stride, 1) as i32);
    let quotient = _mm256_set1_epi32(stride.wrapping_mul(m.neg_inverse) as i32);
    for i in (0..len).step_by(32) {
        emit(i, &v);
        // Shoup and Montgomery products stay below 2p since (2p)^2 < p * 2^32.
        for j in 0..4 {
            v[j] = montgomery_simd::montgomery_mul_256(v[j], u[j], red, modulus);
            u[j] = shoup_mul_256(u[j], factor, quotient, modulus);
        }
    }
    v
}

#[target_feature(enable = "avx2")]
pub fn apply_chirp_avx2(
    data: &mut [u32],
    weights: &[u32],
    kernel: &mut [u32],
    values: &mut [u32; 32],
    jumps: &[u32; 32],
    stride: u32,
    p: u32,
) {
    assert!(p < LAZY_THRESHOLD);
    let m = montgomery_simd::Montgomery::new(p);
    let modulus = _mm256_set1_epi32(p as i32);
    let red = _mm256_set1_epi32(m.neg_inverse as i32);
    // SAFETY: arrays of 32 words and four vectors have the same size.
    let pack = |x: [u32; 32]| unsafe { std::mem::transmute::<[u32; 32], [__m256i; 4]>(x) };
    let unpack = |x: [__m256i; 4]| unsafe { std::mem::transmute::<[__m256i; 4], [u32; 32]>(x) };
    let len = data.len() / 32 * 32;
    let next = chirp_vectors(len, pack(*values), pack(*jumps), stride, m, |i, v| {
        let dst = data[i..].first_chunk_mut().unwrap();
        let x = pack(*dst);
        let y = pack(*weights[i..].first_chunk().unwrap());
        let z =
            std::array::from_fn(|j| montgomery_simd::montgomery_mul_256(y[j], v[j], red, modulus));
        let w = if kernel.is_empty() {
            z
        } else {
            kernel[i..i + 32].copy_from_slice(&unpack(z.map(|a| shrink_avx2(a, modulus))));
            y
        };
        *dst = unpack(std::array::from_fn(|j| {
            montgomery_simd::montgomery_mul_256_canon(x[j], w[j], red, modulus)
        }));
    });
    *values = unpack(next.map(|a| shrink_avx2(a, modulus)));
}

// The input has at least eight rows. Both dimensions are powers of two, h >= 2.
// wide requires the features checked by avx512_supported().
// For an inverse shift, dst is the other half of the same matrix.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn transform_rows<M, const SHIFT: bool, const INVERSE: bool>(
    a: &mut [MInt<M>],
    h: usize,
    wide: bool,
    dst: *mut u32,
    [fr, ir]: [&[[u32; 2]]; 2],
) where
    M: Montgomery32NttModulus,
{
    let w = a.len() / h.max(8);
    let p = a.as_mut_ptr().cast::<u32>();
    let modulus = _mm256_set1_epi32(M::MOD as i32);
    let modulus2 = _mm256_add_epi32(modulus, modulus);
    let scale = if INVERSE || SHIFT {
        MInt::<M>::from(a.len() / h).inv().into_raw()
    } else {
        M::N1
    };
    let multiply = |x, k: u32| {
        montgomery_simd::montgomery_mul_256_fixed(
            x,
            _mm256_set1_epi32(k as i32),
            _mm256_set1_epi32(k.wrapping_mul(M::R) as i32),
            modulus,
        )
    };
    let dim = w.ilog2() as usize;
    let half = a.len() / 16;
    let stages = |inverse: bool, negacyclic: bool| {
        let powers = if inverse {
            &M::INFO.inv_root
        } else {
            &M::INFO.root
        };
        for t in 0..dim / 2 {
            let log = if inverse {
                dim - 2 * t - 2
            } else {
                2 * t + dim % 2
            };
            if SHIFT && log == 0 {
                continue;
            }
            let groups = 1 << log;
            let q = half / (2 * groups);
            if wide && q > 1 || q > 8 {
                let (x, y) = if negacyclic {
                    (powers[log + 3], powers[log + 2])
                } else {
                    (M::N1, M::N1)
                };
                let z = M::mod_mul(x, y);
                let mut root = _mm256_setr_epi32(
                    x as i32,
                    0,
                    y as i32,
                    0,
                    (if inverse { z } else { M::MOD - z }) as i32,
                    0,
                    0,
                    0,
                );
                for i in 0..groups {
                    let addr = p.add(i * 32 * q);
                    if !wide {
                        if inverse {
                            intt_butterfly_avx2::<M, 0>(addr, q, root, M::N1, false, false);
                        } else {
                            ntt_butterfly_avx2::<M, false>(addr, q, root);
                        }
                    } else if inverse {
                        intt_butterfly_avx512::<M, 0>(addr, q, root, M::N1, false, false);
                    } else {
                        ntt_butterfly_avx512::<M, false>(addr, q, root);
                    }
                    root = update_root_avx2(
                        root,
                        packed_rate_avx2::<M>((!i).trailing_zeros() as usize, inverse),
                        modulus,
                    );
                }
                continue;
            }
            let start = if negacyclic { groups } else { 0 };
            if inverse {
                row_stage::<M, true>(p, 2 * half, q, ir, start);
            } else {
                row_stage::<M, false>(p, 2 * half, q, fr, start);
            }
        }
    };
    let small = |width: usize, rev: bool, coset: bool| {
        let tab = if rev { ir } else { fr };
        let len = a.len() / 8;
        for i in 0..len {
            let u = load_block_avx2(p, i);
            let (x, y) = if width == 4 {
                (
                    _mm256_permute2x128_si256::<0>(u, u),
                    _mm256_permute2x128_si256::<0x11>(u, u),
                )
            } else {
                (
                    _mm256_permute4x64_epi64::<0xa0>(u),
                    _mm256_permute4x64_epi64::<0xf5>(u),
                )
            };
            let idx = if coset { len + i } else { i };
            let factor = |k: usize| {
                if width == 4 {
                    _mm256_set1_epi32(tab[idx][k] as i32)
                } else {
                    _mm256_set_m128i(
                        _mm_set1_epi32(tab[2 * idx + 1][k] as i32),
                        _mm_set1_epi32(tab[2 * idx][k] as i32),
                    )
                }
            };
            let prod = |x| shoup_mul_256(x, factor(0), factor(1), modulus);
            let (l, h) = if rev {
                (
                    montgomery_simd::add_mod_256(x, y, modulus2),
                    prod(lazy_sub_avx2(x, y, modulus2)),
                )
            } else {
                let x = shrink_avx2(x, modulus2);
                let y = prod(y);
                (_mm256_add_epi32(x, y), lazy_sub_avx2(x, y, modulus2))
            };
            store_block_avx2(
                p,
                i,
                if width == 4 {
                    _mm256_blend_epi32::<0xf0>(l, h)
                } else {
                    _mm256_blend_epi32::<0xcc>(l, h)
                },
            );
        }
    };
    if SHIFT || INVERSE {
        if h == 2 {
            small(2, true, SHIFT && INVERSE);
        }
        if h < 8 {
            small(4, true, SHIFT && INVERSE);
        }
    }
    if SHIFT {
        stages(true, INVERSE);
        let roots = if INVERSE {
            &M::INFO.inv_root
        } else {
            &M::INFO.root
        };
        let angle = M::mod_mul(scale, roots[2]);
        let pair = |i, stride, x, y| {
            store_block_avx2(p, i, _mm256_add_epi32(x, y));
            store_block_avx2(p, i + stride, lazy_sub_avx2(x, y, modulus2));
        };
        let diff = |x, y| lazy_sub_avx2(x, y, modulus2);
        if dim % 2 == 1 {
            for i in 0..half {
                let x = load_block_avx2(p, i);
                let y = load_block_avx2(p, i + half);
                pair(
                    i,
                    half,
                    multiply(_mm256_add_epi32(x, y), scale),
                    multiply(diff(x, y), angle),
                );
            }
        } else {
            let quarter = half / 2;
            let mix = M::mod_mul(M::mod_add(scale, angle), roots[3]);
            let add = |x, y| montgomery_simd::add_mod_256(x, y, modulus2);
            let sub = |x, y| montgomery_simd::sub_mod_256(x, y, modulus2);
            for i in 0..quarter {
                let [x, y, u, v] = std::array::from_fn(|j| load_block_avx2(p, i + j * quarter));
                let (b, d) = (sub(x, y), sub(u, v));
                let (s, t) = (add(x, y), add(u, v));
                let c = multiply(_mm256_add_epi32(s, t), scale);
                let z = multiply(diff(s, t), angle);
                let (l, r) = if INVERSE {
                    (_mm256_add_epi32(b, d), diff(d, b))
                } else {
                    (diff(b, d), _mm256_add_epi32(b, d))
                };
                pair(i, quarter, add(c, z), multiply(l, mix));
                pair(i + half, quarter, sub(c, z), multiply(r, mix));
            }
        }
        stages(false, !INVERSE);
    } else {
        if INVERSE {
            stages(true, false);
        }
        if dim % 2 == 1 {
            for i in 0..half {
                let x = load_block_avx2(p, i);
                let y = load_block_avx2(p, i + half);
                store_block_avx2(p, i, montgomery_simd::add_mod_256(x, y, modulus2));
                store_block_avx2(p, i + half, montgomery_simd::sub_mod_256(x, y, modulus2));
            }
        }
        if !INVERSE {
            stages(false, false);
        }
    }
    if SHIFT || !INVERSE {
        if h < 8 {
            small(4, false, SHIFT && !INVERSE);
        }
        if h == 2 {
            small(2, false, SHIFT && !INVERSE);
        }
    }
    if SHIFT && INVERSE && h >= 64 && h < a.len() / 16 {
        let mut tile = [_mm256_setzero_si256(); 8];
        for i in (0..a.len()).step_by(8 * h) {
            for j in (0..h).step_by(8) {
                transpose_eight(p.add(i + j), h, tile.as_mut_ptr().cast(), 8);
                let q = dst.add(i + j * 8);
                for (k, x) in tile.iter().enumerate() {
                    let y = load_block_avx2(q, k);
                    store_block_avx2(
                        q,
                        k,
                        montgomery_simd::sub_mod_256(
                            y,
                            normalize_avx2(*x, modulus, modulus2),
                            modulus,
                        ),
                    );
                }
            }
        }
        return;
    }
    for i in 0..half * 2 {
        let u = load_block_avx2(p, i);
        if SHIFT && INVERSE {
            let y = load_block_avx2(dst, i);
            store_block_avx2(
                dst,
                i,
                montgomery_simd::sub_mod_256(y, normalize_avx2(u, modulus, modulus2), modulus),
            );
            continue;
        }
        store_block_avx2(
            p,
            i,
            if INVERSE && !SHIFT {
                shrink_avx2(multiply(u, scale), modulus)
            } else {
                normalize_avx2(u, modulus, modulus2)
            },
        );
    }
}

// Each radix-four group spans 4q blocks. Bit-reversed roots at 2k
// and 2k+1 square to the roots at k and its negative, respectively.
#[inline]
#[target_feature(enable = "avx2")]
unsafe fn row_stage<M, const INVERSE: bool>(
    a: *mut u32,
    n: usize,
    q: usize,
    roots: &[[u32; 2]],
    start: usize,
) where
    M: Montgomery32NttModulus,
{
    let m = _mm256_set1_epi32(M::MOD as i32);
    let m2 = _mm256_add_epi32(m, m);
    let add = |x, y| _mm256_add_epi32(x, y);
    let sub = |x, y| lazy_sub_avx2(x, y, m2);
    let low = |x| shrink_avx2(x, m2);
    let mul = |x, [w, r]: [u32; 2]| {
        shoup_mul_256(
            x,
            _mm256_set1_epi32(w as i32),
            _mm256_set1_epi32(r as i32),
            m,
        )
    };
    let mut p = a;
    for k in start..start + n / (4 * q) {
        let w = roots[k];
        let v = roots[2 * k];
        let u = roots[2 * k + 1];
        for i in 0..q {
            let x = load_block_avx2(p, i);
            let y = load_block_avx2(p, i + q);
            let z = load_block_avx2(p, i + q * 2);
            let t = load_block_avx2(p, i + q * 3);
            let data = if INVERSE {
                let s = low(add(x, y));
                let d = mul(sub(x, y), v);
                let l = low(add(z, t));
                let r = mul(sub(z, t), u);
                [
                    low(add(s, l)),
                    low(add(d, r)),
                    mul(sub(s, l), w),
                    mul(sub(d, r), w),
                ]
            } else {
                let x = low(x);
                let y = low(y);
                let z = mul(z, w);
                let t = mul(t, w);
                let s = low(add(x, z));
                let d = low(sub(x, z));
                let l = mul(add(y, t), v);
                let r = mul(sub(y, t), u);
                [add(s, l), sub(s, l), add(d, r), sub(d, r)]
            };
            for (j, x) in data.into_iter().enumerate() {
                store_block_avx2(p, i + q * j, x);
            }
        }
        p = p.add(q * 32);
    }
}

#[cfg(test)]
mod tests {
    use super::{Modulo998244353 as M, MontgomeryReduction32, convolve_8_avx2, short_rows_avx2};

    #[test]
    fn test_symmetric_product_range() {
        if !is_x86_feature_detected!("avx2") {
            return;
        }
        let p = M::MOD;
        let mut kernel = [0; 128 * 8];
        kernel[64 * 8..65 * 8].fill(p - 1);
        for d in [1, 2] {
            // At block 128, lane 7 accumulates 8(p-1)(p-d). For d=2 REDC exceeds 2p.
            let mut data = [p - d; 256 * 8];
            // SAFETY: AVX2 is available and the kernel holds half as many blocks as data.
            unsafe {
                convolve_8_avx2::<M, true>(data.as_mut_ptr(), kernel.as_ptr(), 256);
            }
            assert!(data.iter().all(|&x| x < 2 * p));
            assert_eq!(data[128 * 8 + 7] % p, M::reduce(8 * u64::from(d)));
        }
    }

    #[test]
    fn test_short_rows_build_range() {
        if !is_x86_feature_detected!("avx2") {
            return;
        }
        let p = M::MOD;
        // From j = 8 on, each of the eight products in the first REDC group is
        // almost 2p², too large to reduce all eight at once.
        let mut src = [[0; 32]; 8];
        for (r, row) in src.iter_mut().enumerate() {
            for (k, x) in row.iter_mut().enumerate() {
                *x = if k < 8 {
                    p - 1 - r as u32
                } else if k.is_multiple_of(2) {
                    0
                } else {
                    p - 1
                };
            }
        }
        let mut dst = [[0u32; 16]; 8];
        // SAFETY: AVX2 is available, src and dst span eight rows, and buf is unused.
        unsafe {
            short_rows_avx2::<M, 32, false, true, false>(
                src.as_ptr().cast(),
                dst.as_mut_ptr().cast(),
                std::ptr::null_mut(),
                None,
                false,
            );
        }
        let p = u64::from(p);
        for (row, out) in src.iter().zip(&dst) {
            let x = |k: usize| u64::from(row[k]);
            let y = |k: usize| if k.is_multiple_of(2) { p - x(k) } else { x(k) };
            for (j, &value) in out.iter().enumerate() {
                let sum: u64 = (0..=j)
                    .map(|k| {
                        let v = if k == j { x(k) } else { 2 * x(k) };
                        v * y(2 * j - k) % p
                    })
                    .sum();
                let expected = (2 * x(2 * j + 1) + u64::from(M::reduce(sum % p))) % p;
                assert_eq!(u64::from(value), expected);
            }
        }
    }
}
