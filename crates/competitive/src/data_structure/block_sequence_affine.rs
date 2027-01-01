use super::{
    BlockSequenceBackend, BlockSequenceKernel, DaryAffinePointKernel, DaryAffineSumKernel,
    DaryDualSegmentTree,
    dary_affine_arithmetic::{mod_add, mod_sub},
    mint_basic::MInt998244353 as M,
    montgomery::{Modulo998244353 as Mod, MontgomeryReduction32},
};

#[cfg(target_arch = "x86_64")]
use {
    super::montgomery_simd::{montgomery_mul_256_fixed, montgomery_mul_512_fixed},
    std::arch::x86_64::*,
};

impl BlockSequenceKernel<M> for DaryAffineSumKernel {
    type Value = u32;
    type Summary = u32;
    type Output = M;
    type Tag = [u32; 2];
    type Action = (M, M);
    fn encode(x: M) -> u32 {
        x.inner()
    }

    #[inline]
    fn decode(x: u32) -> M {
        M::new_unchecked(reduce(x as u64))
    }

    #[inline]
    fn finish(x: u32) -> M {
        Self::decode(x)
    }

    #[inline]
    fn sum(v: &[u32]) -> u32 {
        reduce(v.iter().map(|&x| x as u64).sum())
    }

    #[inline]
    fn sum_blocks(v: &[u32]) -> u32 {
        Self::sum(v)
    }

    #[inline]
    fn combine(left: u32, right: u32) -> u32 {
        mod_add(left, right)
    }

    #[inline]
    fn sub(x: u32, y: u32) -> u32 {
        mod_sub(x, y)
    }

    #[inline]
    fn tag_unit() -> [u32; 2] {
        [1, 0]
    }

    #[inline]
    fn map(s: u32, [a, b]: [u32; 2], n: usize) -> u32 {
        reduce(s as u64 * a as u64 + n as u64 * b as u64)
    }

    #[inline]
    fn apply(v: &mut [u32], tag: [u32; 2], backend: BlockSequenceBackend) {
        affine(backend, v, tag, None)
    }

    fn prepare((a, b): (M, M)) -> [u32; 2] {
        [a.inner(), b.inner()]
    }

    #[inline]
    fn compose([x, y]: [u32; 2], tag: [u32; 2]) -> [u32; 2] {
        [Self::map(x, tag, 0), Self::map(y, tag, 1)]
    }

    #[inline]
    fn update_blocks(
        sums: &mut [u32],
        tags: &mut [[u32; 2]],
        offsets: &[u32],
        tag: [u32; 2],
        backend: BlockSequenceBackend,
    ) {
        affine(backend, sums, tag, Some((tags, offsets)))
    }

    fn update_values(
        values: impl ExactSizeIterator<Item = M>,
        updates: &[(u32, u32, (M, M))],
    ) -> Option<Vec<M>> {
        let mut tree = DaryDualSegmentTree::<DaryAffinePointKernel>::from_keys(values);
        for &(l, r, action) in updates {
            tree.update(l as usize..r as usize, action)
        }
        Some((0..tree.len()).map(|i| tree.get(i)).collect())
    }
}

const P: u32 = Mod::MOD;

#[inline]
fn reduce(z: u64) -> u32 {
    (z % P as u64) as u32
}

#[inline]
fn affine(
    _backend: BlockSequenceBackend,
    v: &mut [u32],
    tag: [u32; 2],
    blocks: Option<(&mut [[u32; 2]], &[u32])>,
) {
    #[cfg(target_arch = "x86_64")]
    if _backend.avx512f() && v.len() >= 16 {
        // SAFETY: AVX-512F is enabled. The tags have two lanes per sum.
        let offsets = blocks.map(|(tags, pos)| {
            unsafe { affine_avx512::<true>(tags.as_flattened_mut(), tag, None) };
            pos
        });
        return unsafe { affine_avx512::<false>(v, tag, offsets) };
    }
    #[cfg(target_arch = "x86_64")]
    if _backend.avx2() && v.len() >= 8 {
        // SAFETY: AVX2 is enabled. The tags have two lanes per sum.
        let offsets = blocks.map(|(tags, pos)| {
            unsafe { affine_avx2::<true>(tags.as_flattened_mut(), tag, None) };
            pos
        });
        return unsafe { affine_avx2::<false>(v, tag, offsets) };
    }
    let offsets = blocks.map(|(tags, pos)| {
        for t in tags {
            *t = DaryAffineSumKernel::compose(*t, tag)
        }
        pos
    });
    for (i, x) in v.iter_mut().enumerate() {
        let n = offsets.map_or(1, |p| (p[i + 1] - p[i]) as usize);
        *x = DaryAffineSumKernel::map(*x, tag, n);
    }
}

#[cfg(target_arch = "x86_64")]
macro_rules! define_affine {
    ($name:ident, $feature:literal, $width:literal, $set:ident, $load:ident, $store:ident,
     $product:ident, $add64:ident, $add:ident, $sub:ident, $shr:ident, $mul:ident, $blend:expr) => {
        #[target_feature(enable = $feature)]
        fn $name<const TAGS: bool>(v: &mut [u32], tag: [u32; 2], offsets: Option<&[u32]>) {
            let [a, b] = tag;
            let factor = |a: u32| {
                let k = reduce((a as u64) << 32);
                ($set(k as i32), $set(k.wrapping_mul(Mod::R) as i32))
            };
            let (k, kr) = factor(a);
            let (m, _) = factor(b);
            let p = $set(P as i32);
            let bias = $set(reduce(b as u64) as i32);
            // Interleaved tags receive the bias on odd lanes only.
            let bias = if TAGS { ($blend)($set(0), bias) } else { bias };
            let count = v.len();
            let edit = |h: usize, c: &[u32; $width]| {
                // SAFETY: c is a full vector.
                let x = unsafe { $load(c.as_ptr().cast()) };
                if let Some(pos) = offsets {
                    let z = pos[h..].first_chunk::<{ $width + 1 }>().unwrap().as_ptr();
                    // SAFETY: the two loads overlap in a window of width + 1.
                    let d = unsafe { $sub($load(z.add(1).cast()), $load(z.cast())) };
                    // With R = 2^32, x < 2p and d < R/4, the dot product is
                    // below (2p + R/4)p < Rp. Its correction adds less than Rp.
                    let dot = |x, d| {
                        let z = $add64($product(x, k), $product(d, m));
                        let q = $product(z, $set(Mod::R as i32));
                        $add64(z, $product(q, p))
                    };
                    let even = $shr::<32>(dot(x, d));
                    let odd = dot($shr::<32>(x), $shr::<32>(d));
                    ($blend)(even, odd)
                } else {
                    // Values and tags stay below 3p: x < 3p gives a product
                    // below p + 3p²/2^32 < 2p, and the bias is below p.
                    $add($mul(x, k, kr, p), bias)
                }
            };
            // Read the overlapping last chunk before any stores.
            let end = edit(count - $width, v.last_chunk().unwrap());
            for (i, c) in v.as_chunks_mut().0.iter_mut().enumerate() {
                let x = edit(i * $width, c);
                // SAFETY: each destination is a full vector.
                unsafe { $store(c.as_mut_ptr().cast(), x) }
            }
            // SAFETY: the last chunk is also a full vector.
            unsafe {
                $store(
                    v.last_chunk_mut::<$width>().unwrap().as_mut_ptr().cast(),
                    end,
                )
            }
        }
    };
}

#[cfg(target_arch = "x86_64")]
define_affine!(
    affine_avx2,
    "avx2",
    8,
    _mm256_set1_epi32,
    _mm256_loadu_si256,
    _mm256_storeu_si256,
    _mm256_mul_epu32,
    _mm256_add_epi64,
    _mm256_add_epi32,
    _mm256_sub_epi32,
    _mm256_srli_epi64,
    montgomery_mul_256_fixed,
    |even, odd| _mm256_blend_epi32::<0xaa>(even, odd)
);
#[cfg(target_arch = "x86_64")]
define_affine!(
    affine_avx512,
    "avx512f",
    16,
    _mm512_set1_epi32,
    _mm512_loadu_si512,
    _mm512_storeu_si512,
    _mm512_mul_epu32,
    _mm512_add_epi64,
    _mm512_add_epi32,
    _mm512_sub_epi32,
    _mm512_srli_epi64,
    montgomery_mul_512_fixed,
    |even, odd| _mm512_mask_blend_epi32(0xaaaa, even, odd)
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_structure::BlockSequence;
    use crate::tools::{WithEmptySegment, Xorshift, testutil::sequence_cases};

    #[test]
    fn affine_edits() {
        let mut rng = Xorshift::default();
        let mut ops = Xorshift::default();
        for values in sequence_cases(&mut rng, 0..=P - 1, 0..=897) {
            let mut v: Vec<_> = values.into_iter().map(M::new_unchecked).collect();
            let mut seq: BlockSequence<_, DaryAffineSumKernel, 32> = v.iter().copied().collect();
            for step in 0..1536 {
                let (l, r) = ops.random(WithEmptySegment(v.len()));
                let x = M::new_unchecked(ops.random(0..P));
                // Long runs of updates are deferred. Interrupt them by each edit.
                let kind = match step % 384 {
                    0..288 => 4,
                    288 => step / 384,
                    _ => ops.random(0..8),
                };
                let l = if matches!(kind, 1 | 2) && !v.is_empty() {
                    l.min(v.len() - 1)
                } else {
                    l
                };
                match kind {
                    0 => {
                        seq.insert(l, x);
                        v.insert(l, x);
                    }
                    1 if l < v.len() => assert_eq!(seq.remove(l), Some(v.remove(l))),
                    2 if l < v.len() => {
                        seq.modify(l, |&z| z + x);
                        v[l] += x;
                    }
                    3 => {
                        let m = ops.random(l..=r);
                        seq.swap_adjacent(l, m, r);
                        v[l..r].rotate_left(m - l);
                    }
                    5 => {
                        seq.reverse(l..r);
                        v[l..r].reverse();
                    }
                    _ => {
                        let y = M::new_unchecked(ops.random(0..P));
                        let a = M::new_unchecked([0, 1, P - 1, x.inner()][step % 4]);
                        seq.update(l..r, (a, y));
                        for z in &mut v[l..r] {
                            *z = a * *z + y;
                        }
                    }
                }
                if step % 384 >= 288 {
                    let (l, r) = ops.random(WithEmptySegment(v.len()));
                    assert_eq!(seq.fold(l..r), v[l..r].iter().copied().sum());
                    assert_eq!(seq.get(l), v.get(l).copied());
                }
            }
            assert!(seq.iter().eq(v));
        }
    }

    #[test]
    fn consecutive_updates() {
        let mut rng = Xorshift::default();
        for n in [1usize, 257, 4097] {
            let mut v: Vec<_> = (0..n).map(|i| M::new_unchecked(i as u32)).collect();
            let mut seq: BlockSequence<_, DaryAffineSumKernel, 31> = v.iter().copied().collect();
            // Small positive values keep prefix sums monotone even across tagged blocks.
            seq.update(.., (M::new_unchecked(0), M::new_unchecked(2)));
            v.fill(M::new_unchecked(2));
            let k = n / 2;
            assert_eq!(
                seq.partition_point_acc(k, |x| x.inner() <= k as u32),
                k + k / 2
            );
            assert_eq!(
                seq.rpartition_point_acc(k, |x| x.inner() <= k as u32),
                k - k / 2
            );
            let limit = n / 16 + 128;
            for count in (limit - 1..=limit + 3).chain(n + 256..=n + 258) {
                seq.reverse(..);
                v.reverse();
                for step in 0..count {
                    let l = rng.random(0..n);
                    let end = if step % 64 == 0 { n } else { (l + 64).min(n) };
                    let r = rng.random(l + 1..=end);
                    let a = M::new_unchecked(rng.random(0..P));
                    let b = M::new_unchecked(rng.random(0..P));
                    seq.update(l..r, (a, b));
                    for x in &mut v[l..r] {
                        *x = *x * a + b;
                    }
                }
                let sum: M = v.iter().copied().sum();
                for k in count..count + 4 {
                    let mut last = M::new_unchecked(0);
                    let pred = |&x: &M| {
                        last = x;
                        true
                    };
                    match k % 4 {
                        0 => assert_eq!(seq.fold(..), sum),
                        1 if count >= n + 256 => {
                            seq.rpartition_point_acc(n / 2, pred);
                            assert_eq!(last, v[..n / 2].iter().copied().sum());
                        }
                        1 => {
                            seq.partition_point_acc(n / 2, pred);
                            assert_eq!(last, v[n / 2..].iter().copied().sum());
                        }
                        2 => assert_eq!(seq.get(n / 2), Some(v[n / 2])),
                        _ => assert!(seq.iter().eq(v.iter().copied())),
                    }
                }
            }
        }
    }

    #[test]
    fn affine_residues() {
        let backend = BlockSequenceBackend::detect();
        let residues = [
            0,
            1,
            P - 1,
            P,
            P + 1,
            2 * P - 1,
            2 * P,
            3 * P - 1,
            // Their Montgomery factors are 1 and P - 1.
            232_013_824,
            766_230_529,
        ];
        for a in residues {
            for b in residues {
                for x in residues {
                    for n in 1..=33 {
                        let mut data = vec![x; n];
                        let mut tags = vec![[x, x]; n];
                        let sum = x.min(2 * P - 1);
                        let mut sums = vec![sum; n];
                        let mut offsets: Vec<_> = (0..=n as u32).map(|i| i * i).collect();
                        offsets[n] = offsets[n - 1] + (1 << 30) - 1;
                        DaryAffineSumKernel::apply(&mut data, [a, b], backend);
                        DaryAffineSumKernel::update_blocks(
                            &mut sums,
                            &mut tags,
                            &offsets,
                            [a, b],
                            backend,
                        );
                        let expected = |x: u32, len: u32| {
                            ((x as u128 * a as u128 + len as u128 * b as u128) % P as u128) as u32
                        };
                        for i in 0..n {
                            for (v, len) in [(data[i], 1), (tags[i][0], 0), (tags[i][1], 1)] {
                                assert!(v < 3 * P);
                                assert_eq!(
                                    DaryAffineSumKernel::decode(v).inner(),
                                    expected(x, len)
                                );
                            }
                            let len = offsets[i + 1] - offsets[i];
                            assert!(sums[i] < 2 * P);
                            assert_eq!(
                                DaryAffineSumKernel::finish(sums[i]).inner(),
                                expected(sum, len)
                            );
                            assert_eq!(
                                DaryAffineSumKernel::map(x, [a, b], len as usize),
                                expected(x, len)
                            );
                        }
                    }
                }
                if a < 2 * P && b < 2 * P {
                    assert_eq!(
                        DaryAffineSumKernel::finish(DaryAffineSumKernel::combine(a, b)).inner(),
                        (a + b) % P
                    );
                    assert_eq!(
                        DaryAffineSumKernel::finish(DaryAffineSumKernel::sub(a, b)).inner(),
                        (a + 2 * P - b) % P
                    );
                }
            }
        }
    }
}
