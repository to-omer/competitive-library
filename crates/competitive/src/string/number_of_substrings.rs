use super::{SuffixArray, SuffixAutomaton};

/// Number of distinct nonempty substrings.
pub fn number_of_substrings_from_bytes(s: &[u8]) -> usize {
    let mut ranks = [0u8; 256];
    for &x in s {
        ranks[x as usize] = 1;
    }
    let mut alphabet = 0;
    for r in &mut ranks {
        alphabet += *r as usize;
        *r = alphabet as u8;
    }
    if alphabet <= 8 {
        // Reversal preserves the count and speeds up Fibonacci words of longer blocks.
        let mut reversed = s.to_vec();
        reversed.reverse();
        return SuffixAutomaton::from_bytes(&reversed).number_of_substrings();
    }
    if alphabet <= 30 {
        let ranked: Vec<_> = s.iter().map(|&x| ranks[x as usize]).collect();
        if let Some(count) = count_by_prefix(&ranked, alphabet) {
            return count;
        }
    }
    SuffixArray::number_of_substrings(s)
}

// Only repeated words of length five can reduce the contribution of
// longer prefixes. One bit per fifth symbol leaves the high bit free.
fn count_by_prefix(s: &[u8], alphabet: usize) -> Option<usize> {
    let n = s.len();
    if n < 64 || alphabet.pow(4) > 2 * n {
        return None;
    }
    // Skip the duplicate filter if a few symbols dominate the sample.
    let mut frequency = [0; 31];
    for &x in s.iter().step_by(n / 64).take(64) {
        frequency[x as usize] += 1;
    }
    if frequency.iter().any(|&x| x > 13) {
        return None;
    }
    let mut rows = vec![0u32; alphabet.pow(4)];
    let mut triples = vec![0u8; alphabet.pow(3)];
    let mut duplicates = vec![0u32; 1 << 14];
    let pair = |x: u8, y: u8| (x as usize - 1) * alphabet + y as usize - 1;
    let mut total = (n - 4) * (n - 3) / 2 + alphabet;
    let mut budget = n;
    let mut repeated = 0;
    for w in s.windows(5) {
        let t = pair(w[0], w[1]) * alphabet + w[2] as usize - 1;
        triples[t] = 1;
        let z = t * alphabet + w[3] as usize - 1;
        let bits = &mut rows[z];
        let v = 1u32 << w[4];
        total += usize::from(*bits == 0);
        if *bits & v != 0 {
            duplicates[z & ((1 << 14) - 1)] |= v;
            repeated += 1;
        }
        *bits |= v;
    }
    if repeated > n / 5 {
        return None;
    }
    let z = pair(s[n - 4], s[n - 3]) * alphabet * alphabet + pair(s[n - 2], s[n - 1]);
    total += usize::from(rows[z] == 0);
    for w in s[n - 4..].windows(3) {
        triples[pair(w[0], w[1]) * alphabet + w[2] as usize - 1] = 1;
    }
    total += triples.iter().map(|&x| x as usize).sum::<usize>();
    let last = pair(s[n - 2], s[n - 1]);
    total += triples
        .chunks(alphabet)
        .enumerate()
        .filter(|(i, b)| *i == last || b.contains(&1))
        .count();
    // A collision in the filter can only add a candidate. Reuse the
    // high bit of each row to distinguish chain heads from letter sets.
    let mut chain = Vec::with_capacity(4 * repeated);
    for (i, w) in s.windows(5).enumerate() {
        let z = pair(w[0], w[1]) * alphabet * alphabet + pair(w[2], w[3]);
        if duplicates[z & ((1 << 14) - 1)] >> w[4] & 1 == 0 {
            continue;
        }
        let row = &mut rows[z];
        let mut p = *row;
        chain.push((i, p));
        *row = 1 << 31 | chain.len() as u32;
        let mut best = 4;
        while p >> 31 != 0 {
            let (j, next) = chain[(p & i32::MAX as u32) as usize - 1];
            p = next;
            let mut len = 4;
            while i + len < n && s[i + len] == s[j + len] {
                len += 1;
            }
            budget = budget.checked_sub(len - 3)?;
            best = best.max(len);
        }
        total -= best - 4;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sequence_cases},
    };

    #[test]
    fn test_number_of_substrings() {
        let mut rng = Xorshift::default();
        let many: Vec<_> = rng.random_iter(1u8..=12).take(1 << 14).collect();
        assert!(count_by_prefix(&many, 12).is_some());
        // A symbol that occurs only within the last four positions.
        let ends = (1..=4).map(|i| {
            let mut s = many.clone();
            s[(1 << 14) - i] = 13;
            assert!(count_by_prefix(&s, 13).is_some());
            s
        });
        let mut mixed = many[..1 << 12].to_vec();
        mixed.extend(rng.random_iter(0u8..2).take(1 << 13));
        let mut repeated = many.clone();
        repeated.copy_within(..64, 5000);
        repeated.copy_within(20..50, 9000);
        for s in exhaustive_sequences([0, 128, 255], 0..=7)
            .chain(sequence_cases(&mut rng, 0..=u8::MAX, 0..=2048))
            .chain(ends)
            .chain([many.clone(), mixed, repeated])
        {
            assert_eq!(
                number_of_substrings_from_bytes(&s),
                SuffixArray::number_of_substrings(&s)
            );
        }
    }
}
