use std::mem::{swap, take};

/// Finds the shortest input prefix that can form each sum with one of the base values.
#[derive(Debug, Clone)]
pub struct SignedPrefixSubsetSum<'a> {
    weights: &'a [i64],
    low: i64,
    times: SignedTimes,
}

impl<'a> SignedPrefixSubsetSum<'a> {
    /// All sums must fit in i64. Requires fewer than u32::MAX weights and space
    /// proportional to the span of the base values plus the sum of absolute weights.
    pub fn new(base: &[i64], weights: &'a [i64]) -> Self {
        let Some(&min) = base.iter().min() else {
            return Self {
                weights,
                low: 0,
                times: SignedTimes::Wide(Vec::new()),
            };
        };
        let (mut low, mut high) = (min, *base.iter().max().unwrap());
        for &x in weights {
            if x < 0 {
                low = low.checked_add(x).unwrap();
            } else {
                high = high.checked_add(x).unwrap();
            }
        }
        assert!(weights.len() < u32::MAX as usize);
        let width = usize::try_from(high.abs_diff(low)).unwrap();
        let times = if weights.len() < u16::MAX as usize {
            SignedTimes::Short(signed_table(base, weights, low, width, true, 0u16, |t| {
                !(t as u16)
            }))
        } else {
            // Keep the word frontier for long inputs. The point frontier
            // would need a second timestamp for every sum.
            SignedTimes::Wide(signed_table(base, weights, low, width, false, 0u32, |t| {
                !(t as u32)
            }))
        };
        Self {
            weights,
            low,
            times,
        }
    }

    pub fn contains(&self, sum: i64) -> bool {
        self.shortest_prefix(sum).is_some()
    }

    /// Length of the shortest prefix that can reach this sum.
    pub fn shortest_prefix(&self, sum: i64) -> Option<usize> {
        let k = usize::try_from(sum.wrapping_sub(self.low) as u64).ok()?;
        match &self.times {
            SignedTimes::Short(first) => {
                let v = *first.get(k)?;
                (v != 0).then_some(!v as usize)
            }
            SignedTimes::Wide(first) => {
                let v = *first.get(k)?;
                (v != 0).then_some(!v as usize)
            }
        }
    }

    /// Returns the starting value and increasing zero-based weight indices.
    pub fn restore(&self, mut sum: i64) -> Option<(i64, Vec<usize>)> {
        let mut out = Vec::new();
        loop {
            let i = self.shortest_prefix(sum)?;
            if i == 0 {
                break;
            }
            out.push(i - 1);
            sum -= self.weights[i - 1];
        }
        out.reverse();
        Some((sum, out))
    }
}

#[derive(Debug, Clone)]
enum SignedTimes {
    Short(Vec<u16>),
    Wide(Vec<u32>),
}

fn signed_table<T>(
    base: &[i64],
    weights: &[i64],
    low: i64,
    width: usize,
    adapt: bool,
    never: T,
    time: impl Fn(usize) -> T,
) -> Vec<T>
where
    T: Copy + PartialOrd,
{
    // Complemented times leave zero for unreachable sums.
    let zero = time(0);
    let mut first = vec![never; width.checked_add(1).unwrap()];
    let mut bits = vec![0; width / 64 + 1];
    let mut right = Vec::new();
    let mut lower = width;
    let mut upper = 0;
    for &x in base {
        let j = x.abs_diff(low) as usize;
        lower = lower.min(j);
        upper = upper.max(j);
        if bits[j / 64] == 0 {
            right.push(j / 64);
        }
        bits[j / 64] |= 1u64 << (j % 64);
        first[j] = zero;
    }
    let mut left = right.clone();
    let mut nr = Vec::new();
    let mut nl = Vec::new();
    let mut h = 0;
    let mut seen = vec![false; bits.len()];
    let mut tmp = vec![0; bits.len()];

    // When the frontier touches many words but adds few bits per word,
    // individual endpoints avoid visiting the adjacent words on each shift.
    let mut changes = 0;
    let mut words = 0;
    let goal = width / 32;
    let mut probe = adapt && weights.len() >= 256;
    let early = probe && interleaved(weights, false);
    for (i, &b) in weights.iter().enumerate() {
        if b == 0 {
            continue;
        }
        let q = b.div_euclid(64);
        let offset = b.rem_euclid(64);
        let shifted = |k: usize| {
            let j = k as i64 - q;
            let lo = bits.get(j as usize).copied().unwrap_or(0);
            if offset == 0 {
                lo
            } else {
                (lo << offset) | (bits.get((j - 1) as usize).copied().unwrap_or(0) >> (64 - offset))
            }
        };
        // For U and its translate V = U + b, keep both V \ U and U \ V.
        // A run of either difference with step h starts at an endpoint
        // of a previous run in U or in its translated copy.
        let (rs, ls, step) = {
            let (r, l) = (right.as_slice(), left.as_slice());
            // Another shift of the same magnitude only extends the old
            // endpoints, exchanging their roles if the sign changes.
            if b == h {
                ([(r, b), (&[][..], 0)], [(l, 0), (&[][..], 0)], 0)
            } else if b == -h {
                ([(l, b), (&[][..], 0)], [(r, 0), (&[][..], 0)], 0)
            } else {
                ([(r, h), (l, b)], [(l, 0), (r, h + b)], h)
            }
        };
        if b < 0 {
            lower -= b.unsigned_abs() as usize;
        } else {
            upper += b as usize;
        }
        // Two endpoint lists can each touch neighbors on both sides.
        // Scan the span once when these probes would dominate.
        if (right.len() + left.len()) * 12 > (upper - lower) / 64 && b != h && b != -h {
            nr.clear();
            nl.clear();
            for k in lower / 64..=upper / 64 {
                let d = shifted(k);
                let r = d & !bits[k];
                if r != 0 {
                    tmp[k] = r;
                    nr.push(k);
                }
                if bits[k] & !d != 0 {
                    nl.push(k);
                }
            }
        } else {
            frontier(&mut nr, rs, step, bits.len(), |k| {
                if tmp[k] != 0 {
                    return false;
                }
                tmp[k] = shifted(k) & !bits[k];
                tmp[k] != 0
            });
            frontier(&mut nl, ls, step, bits.len(), |k| {
                if seen[k] || bits[k] & !shifted(k) == 0 {
                    return false;
                }
                seen[k] = true;
                true
            });
            for &k in &nl {
                seen[k] = false;
            }
        }
        let mut points = None;
        if probe {
            words += nr.len();
            let added: usize = nr.iter().map(|&k| tmp[k].count_ones() as usize).sum();
            changes += added;
            if early || changes >= goal {
                probe = false;
                let span = upper - lower;
                let suffix = &weights[i..];
                // Isolated changes favor individual endpoints, unless equal
                // shifts can reuse both lists of boundary words.
                let sparse = changes * 8 >= span
                    && changes * 3 <= 5 * words
                    && changes * 3 <= span
                    && weights
                        .windows(2)
                        .filter(|w| w[0].unsigned_abs() == w[1].unsigned_abs())
                        .count()
                        * 3
                        < weights.len();
                // Sparse intervals and word-aligned shifts still benefit
                // from skipping whole words, even for a small alphabet.
                let points_useful = changes * 7 >= span
                    && (changes * 2 <= span
                        || weights.iter().filter(|&&x| x % 64 != 0).count() > weights.len() / 8);
                // A few distinct shifts in the suffix alone are less
                // predictive. Wait until at least half the span is covered.
                if early
                    || sparse
                    || points_useful
                        && (changes < 3 * words && interleaved(weights, true)
                            || changes < 4 * words
                                && changes * 2 > span
                                && added < 3 * nr.len()
                                && interleaved(suffix, true))
                {
                    let mut next_r = Vec::new();
                    let mut next_l = Vec::new();
                    let append = |out: &mut Vec<i64>, k: usize, mut d: u64| {
                        while d != 0 {
                            out.push((k * 64 + d.trailing_zeros() as usize) as i64);
                            d &= d - 1;
                        }
                    };
                    for &k in &nr {
                        append(&mut next_r, k, tmp[k]);
                    }
                    for &k in &nl {
                        append(&mut next_l, k, bits[k] & !shifted(k));
                    }
                    points = Some((next_r, next_l));
                }
            }
        }
        for &k in &nr {
            let mut d = take(&mut tmp[k]);
            bits[k] |= d;
            let t = time(i + 1);
            if d == u64::MAX {
                first[k * 64..][..64].fill(t);
            } else {
                while d != 0 {
                    first[k * 64 + d.trailing_zeros() as usize] = t;
                    d &= d - 1;
                }
            }
        }
        swap(&mut left, &mut nl);
        swap(&mut right, &mut nr);
        h = b;
        if let Some((right, left)) = points {
            extend_points(&mut first, weights, i + 1, right, left, never, &time);
            break;
        }
    }
    first
}

// Continue from the weight at start with lists of single endpoints, as in
// signed_table: right holds the newly reachable sums, left the sums whose
// translate by the previous weight was not reachable.
fn extend_points<T>(
    first: &mut [T],
    weights: &[i64],
    start: usize,
    mut right: Vec<i64>,
    mut left: Vec<i64>,
    never: T,
    time: impl Fn(usize) -> T,
) where
    T: Copy + PartialOrd,
{
    let width = first.len() - 1;
    let mut h = weights[start - 1];
    let mut seen = vec![never; first.len()];
    let mut nr = vec![];
    let mut nl = vec![];
    for (k, &b) in weights.iter().enumerate().skip(start) {
        if b == 0 {
            continue;
        }
        let t = time(k + 1);
        nr.clear();
        nl.clear();
        if b == h || b == -h {
            if b != h {
                swap(&mut left, &mut right);
            }
            right.retain_mut(|p| {
                *p += b;
                if first[*p as usize] != never {
                    return false;
                }
                first[*p as usize] = t;
                true
            });
            left.retain(|&p| !first.get((p - b) as usize).is_some_and(|&z| z > t));
            h = b;
            continue;
        }
        // The endpoints of the last two differences seed runs of step h.
        for x in right
            .iter()
            .map(|&p| p + h)
            .chain(left.iter().map(|&p| p + b))
        {
            let mut j = x;
            while j >= 0
                && j <= width as i64
                && first[j as usize] == never
                && first.get((j - b) as usize).is_some_and(|&z| z > t)
            {
                first[j as usize] = t;
                nr.push(j);
                j += h;
            }
        }
        for x in left.iter().copied().chain(right.iter().map(|&p| p + h + b)) {
            let mut j = x;
            while j >= 0
                && j <= width as i64
                && first[j as usize] > t
                && seen[j as usize] != t
                && !first.get((j - b) as usize).is_some_and(|&z| z > t)
            {
                seen[j as usize] = t;
                nl.push(j);
                j += h;
            }
        }

        swap(&mut right, &mut nr);
        swap(&mut left, &mut nl);
        h = b;
    }
}

// Long runs keep extending the same few words cheaply. With a few
// scattered residues, switch only when the common magnitudes are close.
fn interleaved(a: &[i64], sparse_words: bool) -> bool {
    let mut counts = [(0u64, 0usize); 16];
    let mut n = 0;
    let mut last = 0;
    let mut changes = 0;
    for &x in a {
        let x = x.unsigned_abs();
        if x == 0 {
            continue;
        }
        if x != last {
            changes += 1;
            last = x;
        }
        if let Some(c) = counts[..n].iter_mut().find(|c| c.0 == x) {
            c.1 += 1;
        } else if n < counts.len() {
            counts[n] = (x, 1);
            n += 1;
        } else {
            return false;
        }
    }
    if changes <= a.len() / 8 {
        return false;
    }
    // More than one eighth of the entries change magnitude, so at
    // least one value occurs at least len / (8 * n) times.
    let mut common = counts[..n]
        .iter()
        .filter(|c| c.1 * n * 8 >= a.len())
        .map(|c| c.0);
    let x = common.next().unwrap();
    n == 2
        || sparse_words && counts[..n].iter().all(|c| c.1 * n * 8 >= a.len())
        || common.all(|y| x.abs_diff(y) <= 4)
}

#[inline(always)]
fn frontier(
    next: &mut Vec<usize>,
    starts: [(&[usize], i64); 2],
    step: i64,
    len: usize,
    mut visit: impl FnMut(usize) -> bool,
) {
    next.clear();
    let mut propagate = |next: &mut Vec<usize>, k: usize, shift: i64| {
        let j = k as i64 + (shift >> 6);
        if (j as usize) < len && visit(j as usize) {
            next.push(j as usize);
        }
        if shift & 63 != 0 && ((j + 1) as usize) < len && visit((j + 1) as usize) {
            next.push((j + 1) as usize);
        }
    };
    for (words, shift) in starts {
        for &k in words {
            propagate(next, k, shift);
        }
    }
    if step == 0 {
        return;
    }
    let mut i = 0;
    while i < next.len() {
        let k = next[i];
        propagate(next, k, step);
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_structure::BitSet,
        rand,
        tools::{
            Xorshift,
            testutil::{exhaustive_sequences, sequence_cases},
        },
    };

    #[test]
    fn test_signed_prefix_subset_sum() {
        let check = |base: &[i64], a: &[i64]| {
            let table = SignedPrefixSubsetSum::new(base, a);
            let lo =
                base.iter().min().copied().unwrap_or(0) + a.iter().filter(|&&x| x < 0).sum::<i64>();
            let hi =
                base.iter().max().copied().unwrap_or(0) + a.iter().filter(|&&x| x > 0).sum::<i64>();
            let mut dp = BitSet::new((hi - lo + 1) as usize);
            let mut expected = vec![None; dp.len()];
            for &x in base {
                dp.set((x - lo) as usize, true);
                expected[(x - lo) as usize] = Some(0);
            }
            for (i, &x) in a.iter().enumerate() {
                let mut added = dp.clone();
                if x < 0 {
                    dp.shr_bitor_assign(-x as usize);
                } else {
                    dp.shl_bitor_assign(x as usize);
                }
                added ^= &dp;
                for j in added.iter_ones() {
                    expected[j] = Some(i + 1);
                }
            }
            for j in (lo.saturating_sub(1)..=hi.saturating_add(1)).chain([i64::MIN, i64::MAX]) {
                let t = if (lo..=hi).contains(&j) {
                    expected[(j - lo) as usize]
                } else {
                    None
                };
                assert_eq!(table.contains(j), t.is_some());
                assert_eq!(table.shortest_prefix(j), t);
                if (lo..hi).contains(&j) && (j - lo) % ((hi - lo) / 128 + 1) != 0 {
                    continue;
                }
                let path = table.restore(j);
                assert_eq!(path.is_some(), t.is_some());
                if let Some((x, ids)) = path {
                    assert!(base.contains(&x));
                    assert!(ids.windows(2).all(|p| p[0] < p[1]));
                    assert_eq!(Some(ids.last().map_or(0, |&i| i + 1)), t);
                    assert_eq!(j, ids.iter().map(|&i| a[i]).sum::<i64>() + x);
                }
            }
        };
        for a in exhaustive_sequences(-2..=2i64, 0..=4) {
            for base in [&[][..], &[0], &[3, -1, 3]] {
                check(base, &a);
            }
        }
        check(&[i64::MIN], &[64, 0, 1]);
        check(&[i64::MAX], &[-64, -1]);
        // Times take 32 bits from this length on.
        for n in [65534, 65535] {
            let mut a = vec![0; n];
            a[n - 1] = -1;
            check(&[0], &a);
        }
        // Weights near multiples of a stride. How often it changes, and how
        // many bits change together, decide which method applies.
        let mut rng = Xorshift::default();
        for step in [1, 16, 32, 63, 64, 65, 129, 257] {
            let sequences: Vec<_> = sequence_cases(&mut rng, -64..=63i64, 5..=320).collect();
            for mut a in sequences {
                let n = a.len();
                let rows = (30000 / (n as i64 * step)).max(1);
                rand!(rng, sign: -1..=1i64, others: 0..=9usize, m: 1..4usize);
                for x in &mut a {
                    let y = x.abs() / 4 % rows * step + x.abs() % 4;
                    *x = if *x * sign < 0 { -y } else { y };
                }
                let others = rng
                    .random_iter((0..n, -2 * step..=2 * step, 0..=1i64))
                    .take(others.min(n / 8));
                for (i, x, nonzero) in others {
                    a[i] = x * nonzero;
                }
                rand!(rng, base: [-2 * step..=2 * step; m]);
                check(&base, &a);
            }
        }
    }
}
