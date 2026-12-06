use super::{SliceSortExt, prefetch_block};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

/// Rectangles are `(left, bottom, right, top)`.
pub fn area_of_union_of_rectangles(rectangles: &[(u32, u32, u32, u32)]) -> u64 {
    let capacity = 2 * rectangles.len();
    let mut endpoints = Vec::with_capacity(capacity);
    for (i, &(l, d, r, u)) in rectangles.iter().enumerate() {
        if l < r && d < u {
            endpoints.push((d, 2 * i as u32));
            endpoints.push((u, 2 * i as u32 + 1));
        }
    }
    if endpoints.is_empty() {
        return 0;
    }
    endpoints.radix_sort_by_key(|&(y, _)| y);
    let mut ranks = vec![0; capacity];
    let mut ys = Vec::with_capacity(endpoints.len());
    ys.push(endpoints[0].0);
    for (y, slot) in endpoints {
        if y != ys[ys.len() - 1] {
            ys.push(y);
        }
        ranks[slot as usize] = (ys.len() - 1) as u32;
    }

    let mut events = Vec::with_capacity(capacity);
    for (&(l, _, r, _), &[d, u]) in rectangles.iter().zip(ranks.as_chunks().0) {
        if d < u {
            events.push((l, d, u));
            events.push((r, u, d));
        }
    }
    events.radix_sort_by_key(|&(x, _, _)| x);

    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 was detected above.
        return unsafe { sweep_avx2(&events, &ys) };
    }
    sweep::<false>(&events, &ys, CoverageBlock::update_scalar)
}

const WIDTH: usize = 8;

#[derive(Clone, Default)]
#[repr(align(64))]
struct CoverageBlock {
    // Full covers of each child and its uncovered length before those covers.
    count: [u32; WIDTH],
    gap: [u32; WIDTH],
}

impl CoverageBlock {
    #[inline(always)]
    fn repair(&mut self, lane: usize, difference: u32) -> u32 {
        if difference == 0 {
            return 0;
        }
        self.gap[lane] = self.gap[lane].wrapping_add(difference);
        if self.count[lane] == 0 { difference } else { 0 }
    }

    #[inline(always)]
    fn update_scalar(&mut self, delta: u32, first: usize, last: usize) -> u32 {
        let threshold = delta >> 31;
        let mut changed = 0u32;
        for lane in first..last {
            if self.count[lane] == threshold {
                changed += self.gap[lane];
            }
            self.count[lane] = self.count[lane].wrapping_add(delta);
        }
        changed.wrapping_mul(delta.wrapping_neg())
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    #[inline]
    fn update_avx2(&mut self, delta: u32, first: usize, last: usize) -> u32 {
        let lanes = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
        let before = _mm256_cmpgt_epi32(_mm256_set1_epi32(first as i32), lanes);
        let below_end = _mm256_cmpgt_epi32(_mm256_set1_epi32(last as i32), lanes);
        let selected = _mm256_andnot_si256(before, below_end);
        // SAFETY: count and gap each hold eight u32 values.
        unsafe {
            let counts = _mm256_loadu_si256(self.count.as_ptr().cast());
            let threshold = _mm256_set1_epi32((delta >> 31) as i32);
            let crossing = _mm256_and_si256(selected, _mm256_cmpeq_epi32(counts, threshold));
            let adjustment = _mm256_and_si256(selected, _mm256_set1_epi32(delta as i32));
            _mm256_storeu_si256(
                self.count.as_mut_ptr().cast(),
                _mm256_add_epi32(counts, adjustment),
            );
            if _mm256_testz_si256(crossing, crossing) != 0 {
                return 0;
            }
            let changed = _mm256_and_si256(_mm256_loadu_si256(self.gap.as_ptr().cast()), crossing);
            let sum = _mm_add_epi32(
                _mm256_castsi256_si128(changed),
                _mm256_extracti128_si256(changed, 1),
            );
            let sum = _mm_add_epi32(sum, _mm_shuffle_epi32::<0x4e>(sum));
            let sum = _mm_add_epi32(sum, _mm_shuffle_epi32::<0xb1>(sum));
            (_mm_cvtsi128_si32(sum) as u32).wrapping_mul(delta.wrapping_neg())
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn sweep_avx2(events: &[(u32, u32, u32)], ys: &[u32]) -> u64 {
    sweep::<true>(events, ys, |block, delta, first, last| {
        block.update_avx2(delta, first, last)
    })
}

#[inline(always)]
fn sweep<const PREFETCH: bool>(
    events: &[(u32, u32, u32)],
    ys: &[u32],
    update_block: impl Fn(&mut CoverageBlock, u32, usize, usize) -> u32,
) -> u64 {
    // Zero-length leaves at the ends let both update boundaries refer to excluded leaves.
    let mut leaves = vec![CoverageBlock::default(); (ys.len() + 1).div_ceil(WIDTH)];
    for (i, pair) in ys.windows(2).enumerate() {
        let index = i + 1;
        leaves[index / WIDTH].gap[index % WIDTH] = pair[1] - pair[0];
    }
    let mut levels = vec![leaves];
    while let Some(level) = levels.last().filter(|level| level.len() > 1) {
        let mut parents = vec![CoverageBlock::default(); level.len().div_ceil(WIDTH)];
        for (i, block) in level.iter().enumerate() {
            parents[i / WIDTH].gap[i % WIDTH] = block.gap.iter().sum();
        }
        levels.push(parents);
    }

    let height = ys[ys.len() - 1] - ys[0];
    let mut uncovered = height;
    let mut previous = events[0].0;
    let mut area = 0;
    for (index, &(x, first, last)) in events.iter().enumerate() {
        if PREFETCH && let Some(&(_, a, b)) = events.get(index + 12) {
            let leaves = &levels[0];
            for leaf in [a.min(b) as usize / WIDTH, (a.max(b) as usize + 1) / WIDTH] {
                prefetch_block(&leaves[leaf]);
            }
        }
        area += u64::from(x - previous) * u64::from(height - uncovered);
        previous = x;
        // Reversed ranks encode a closing event and a modular delta of -1.
        let delta = 1u32.wrapping_sub(2 * u32::from(first > last));
        let left = first.min(last) as usize;
        let right = first.max(last) as usize + 1;
        uncovered = uncovered.wrapping_add(update(&mut levels, left, right, delta, &update_block));
    }
    area
}

#[inline(always)]
fn update(
    levels: &mut [Vec<CoverageBlock>],
    mut left: usize,
    mut right: usize,
    delta: u32,
    update_block: &impl Fn(&mut CoverageBlock, u32, usize, usize) -> u32,
) -> u32 {
    let mut left_gap = 0u32;
    let mut right_gap = 0u32;
    let mut levels = levels.iter_mut();
    while let Some(blocks) = levels.next() {
        let left_group = left / WIDTH;
        let right_group = right / WIDTH;
        let left_lane = left % WIDTH;
        let right_lane = right % WIDTH;
        let first = left_lane + 1;
        let last = right_lane;
        let left_block = &mut blocks[left_group];
        // Read the gap vector for full children before writing the boundary lanes.
        if left_group == right_group {
            let changed = if first < last {
                update_block(left_block, delta, first, last)
            } else {
                0
            };
            left_gap = left_block.repair(left_lane, left_gap);
            left_gap = left_gap
                .wrapping_add(left_block.repair(right_lane, right_gap))
                .wrapping_add(changed);
            let mut index = left_group;
            for blocks in levels {
                if left_gap == 0 {
                    break;
                }
                left_gap = blocks[index / WIDTH].repair(index % WIDTH, left_gap);
                index /= WIDTH;
            }
            return left_gap;
        }
        let left_changed = if first < WIDTH {
            update_block(left_block, delta, first, WIDTH)
        } else {
            0
        };
        left_gap = left_changed.wrapping_add(left_block.repair(left_lane, left_gap));
        let right_block = &mut blocks[right_group];
        let right_changed = if last != 0 {
            update_block(right_block, delta, 0, last)
        } else {
            0
        };
        right_gap = right_changed.wrapping_add(right_block.repair(right_lane, right_gap));
        left = left_group;
        right = right_group;
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    #[test]
    fn test_area_of_union_of_rectangles() {
        let intervals: Vec<_> = (0..=2).flat_map(|l| (l..=2).map(move |r| (l, r))).collect();
        let rectangles: Vec<_> = intervals
            .iter()
            .flat_map(|&(l, r)| intervals.iter().map(move |&(d, u)| (l, d, r, u)))
            .collect();
        for coordinates in [[0, 1, 2], [0, u32::MAX - 1, u32::MAX]] {
            for rectangles in exhaustive_sequences(rectangles.iter().copied(), 0..=2) {
                let input: Vec<_> = rectangles
                    .into_iter()
                    .map(|(l, d, r, u)| {
                        (
                            coordinates[l],
                            coordinates[d],
                            coordinates[r],
                            coordinates[u],
                        )
                    })
                    .collect();
                let expected: u64 = (0..2)
                    .flat_map(|x| (0..2).map(move |y| (x, y)))
                    .filter(|&(x, y)| {
                        input.iter().any(|&(l, d, r, u)| {
                            l <= coordinates[x]
                                && coordinates[x] < r
                                && d <= coordinates[y]
                                && coordinates[y] < u
                        })
                    })
                    .map(|(x, y)| {
                        (coordinates[x + 1] - coordinates[x]) as u64
                            * (coordinates[y + 1] - coordinates[y]) as u64
                    })
                    .sum();
                assert_eq!(area_of_union_of_rectangles(&input), expected);
            }
        }

        let mut rng = Xorshift::default();
        for n in [5, 6, 7, 61, 62, 63, 509, 510, 511] {
            for _ in 0..24 {
                let y = |i: u32| i * 8_000_001;
                let mut rectangles = vec![(0, 0, 3, y(1)), (3, y(1), 4, y(2))];
                for i in 0..n {
                    let l = rng.random(0..32);
                    let r = rng.random(l..=32);
                    let d = rng.random(0..=i);
                    rectangles.push((l, y(d), r, y(i + 1)));
                    rectangles.push((32, y(i), 33, y(i + 1)));
                }
                let mut expected = 0;
                let mut intervals = Vec::new();
                for x in 0..33 {
                    intervals.clear();
                    intervals.extend(
                        rectangles
                            .iter()
                            .filter(|&&(l, _, r, _)| l <= x && x < r)
                            .map(|&(_, d, _, u)| (d, u)),
                    );
                    intervals.sort_unstable();
                    let mut end = 0;
                    for &(d, u) in &intervals {
                        expected += u64::from(u.saturating_sub(end.max(d)));
                        end = end.max(u);
                    }
                }
                assert_eq!(area_of_union_of_rectangles(&rectangles), expected);
            }
        }
    }
}
