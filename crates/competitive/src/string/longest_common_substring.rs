use super::SuffixAutomaton;
use std::{collections::BTreeMap, ops::Range};

/// Returns matching ranges in s and t.
pub fn longest_common_substring<T>(s: &[T], t: &[T]) -> (Range<usize>, Range<usize>)
where
    T: Ord,
{
    if s.len() > t.len() {
        let (b, a) = longest_common_substring(t, s);
        return (a, b);
    }
    let mut alphabet = BTreeMap::new();
    let sa = SuffixAutomaton::from_iter(s.iter().map(|x| {
        let next = alphabet.len();
        *alphabet.entry(x).or_insert(next)
    }));
    sa.longest_common_substring(
        t.iter()
            .map(|x| alphabet.get(x).copied().unwrap_or(usize::MAX)),
    )
}

pub fn longest_common_substring_from_bytes(s: &[u8], t: &[u8]) -> (Range<usize>, Range<usize>) {
    if s.len() > t.len() {
        let (b, a) = longest_common_substring_from_bytes(t, s);
        return (a, b);
    }
    if t.starts_with(s) {
        return (0..s.len(), 0..s.len());
    }
    if let Some(ranges) = sample(s, t) {
        return ranges;
    }
    SuffixAutomaton::from_bytes(s).longest_common_substring(t.iter().copied().map(usize::from))
}

// Every match of length width + stride - 1 contains a sampled word.
// The budget includes exact comparisons, even for hash collisions.
fn sample(s: &[u8], t: &[u8]) -> Option<(Range<usize>, Range<usize>)> {
    if s.len() < 16 {
        return None;
    }
    let mut counts = [0usize; 256];
    for &c in s.iter().step_by((s.len() / 256).max(1)).take(256) {
        counts[c as usize] += 1;
    }
    let pairs = |n: usize| n * n.saturating_sub(1);
    let equal: usize = counts.iter().map(|&c| pairs(c)).sum();
    // For independent symbols a word has roughly n * p^width hits, where p is
    // the probability that two symbols agree. A wrong guess only costs time.
    let p = equal.max(1) as f64 / pairs(s.len().min(256)) as f64;
    let width = (((s.len() * 32) as f64).ln() / p.recip().ln())
        .ceil()
        .clamp(4., 24.) as usize;
    let s_step = 3;
    let t_step = if width >= 12 { 2 } else { 1 };
    // The two steps are coprime, so the first aligned word starts
    // within stride positions of the start of any sufficiently long match.
    let stride = s_step * t_step;
    let mut best = (0, 0, 0);
    let hash = |word: &[u8]| {
        const MULT: u64 = 0x9e3779b97f4a7c15;
        let x = if word.len() < 8 {
            let a = u32::from_le_bytes(word[..4].try_into().unwrap());
            let b = u32::from_le_bytes(word[word.len() - 4..].try_into().unwrap());
            (a as u64) << 32 | b as u64
        } else {
            let mut a = u64::from_le_bytes(word[..8].try_into().unwrap());
            if word.len() > 16 {
                a = a.wrapping_mul(MULT) ^ u64::from_le_bytes(word[8..16].try_into().unwrap());
            }
            a.wrapping_mul(MULT) ^ u64::from_le_bytes(word[word.len() - 8..].try_into().unwrap())
        };
        (x.wrapping_mul(MULT) >> 32) as u32
    };
    let size = (s.len() / s_step).next_power_of_two();
    let mut head = vec![(0u32, 0u32); size];
    let mut prev = Vec::with_capacity(s.len() / s_step + 1);
    for (i, w) in s.windows(width).step_by(s_step).enumerate() {
        let key = hash(w);
        let slot = &mut head[key as usize & (size - 1)];
        prev.push(slot.1);
        slot.0 |= 1u32 << (key >> 27);
        slot.1 = i as u32 + 1;
    }
    let mut budget = t.len().saturating_mul(4);
    for (j, w) in t.windows(width).step_by(t_step).enumerate() {
        let j = j * t_step;
        if t.len() - j + stride - 1 <= best.2 {
            break;
        }
        let key = hash(w);
        let (bits, mut entry) = head[key as usize & (size - 1)];
        if bits >> (key >> 27) & 1 == 0 {
            continue;
        }
        while entry != 0 {
            if budget == 0 {
                return None;
            }
            budget -= 1;
            let id = entry as usize - 1;
            let i = id * s_step;
            if s[i..i + width] == *w {
                let mut back = 0;
                while back < stride && back < i.min(j) && s[i - back - 1] == t[j - back - 1] {
                    back += 1;
                }
                if back < stride {
                    let mut len = width;
                    while i + len < s.len() && j + len < t.len() && s[i + len] == t[j + len] {
                        len += 1;
                    }
                    if back + len > best.2 {
                        best = (i - back, j - back, back + len);
                    }
                    budget = budget.saturating_sub(len);
                }
                budget = budget.saturating_sub(back);
            }
            entry = prev[id];
        }
    }
    let (a, b, n) = best;
    (n >= width + stride - 2).then_some((a..a + n, b..b + n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, fibonacci_word},
    };

    #[test]
    fn test_longest_common_substring() {
        let mut rng = Xorshift::default();
        let check = |s: &[u16], t: &[u16]| {
            let (a, b) = longest_common_substring(s, t);
            assert_eq!(s[a.clone()], t[b]);
            let mut dp = vec![0; t.len() + 1];
            let mut best = 0;
            for x in s {
                for (j, y) in t.iter().enumerate().rev() {
                    dp[j + 1] = if x == y { dp[j] + 1 } else { 0 };
                    best = best.max(dp[j + 1]);
                }
            }
            assert_eq!(a.len(), best);
            if s.iter().chain(t).all(|&c| c <= 255) {
                let bytes = |s: &[u16]| s.iter().map(|&c| c as u8).collect::<Vec<_>>();
                let (a, b) = longest_common_substring_from_bytes(&bytes(s), &bytes(t));
                assert_eq!(s[a.clone()], t[b]);
                assert_eq!(a.len(), best);
            }
        };
        for s in exhaustive_sequences(0..2, 0..=6) {
            for t in exhaustive_sequences(0..2, 0..=6) {
                check(&s, &t);
            }
        }
        for sigma in [1, 2, 3, 5, 12, 26, 512] {
            for shift in 0..32 {
                let s: Vec<_> = rng.random_iter(0..sigma).take(128).collect();
                let mut t: Vec<_> = rng.random_iter(0..sigma).take(160).collect();
                check(&s, &t);
                t[shift..shift + 64].copy_from_slice(&s[32 - shift..96 - shift]);
                check(&t, &s);
            }
        }
        for s in exhaustive_sequences(1..=3, 1..=4) {
            let a: Vec<_> = s
                .iter()
                .enumerate()
                .flat_map(|(i, &n)| std::iter::repeat_n((i % 2) as u16, 16 * n))
                .collect();
            let mut b = a.clone();
            b.extend_from_slice(&[1; 25]);
            b.rotate_left(7);
            check(&a, &b);
        }
        check(&[0; 128], &[256; 128]);
        let fib: Vec<_> = fibonacci_word(610).into_iter().map(u16::from).collect();
        let mut shifted = fib.clone();
        shifted.rotate_left(137);
        check(&fib, &shifted);
    }

    #[test]
    fn test_sample_alignment() {
        let s: Vec<_> = (0..128).collect();
        for width in 1..=12 {
            for offset in 0..6 {
                let mut t = vec![255; 160];
                t[..width].copy_from_slice(&s[..width]);
                t[159 - width..].copy_from_slice(&s[30 + offset..31 + offset + width]);
                let (a, b) = longest_common_substring_from_bytes(&s, &t);
                assert_eq!(s[a.clone()], t[b]);
                assert_eq!(a.len(), width + 1);
            }
        }
        let mut rng = Xorshift::default();
        let bits: Vec<_> = rng.random_iter(0..2).take(256).collect();
        for offset in 0..6 {
            for shift in 0..6 {
                let mut t = vec![2; 300];
                t[..24].copy_from_slice(&bits[..24]);
                t[100 + shift..132 + shift].copy_from_slice(&bits[150 + offset..182 + offset]);
                let (a, b) = longest_common_substring_from_bytes(&bits, &t);
                assert_eq!(bits[a.clone()], t[b]);
                assert_eq!(a.len(), 32);
            }
        }
    }
}
