use super::StringSearch;

/// Returns maximal repetitions (least period, start, exclusive end) in lexicographic order.
pub fn run_enumerate<T>(s: &[T]) -> Vec<(usize, usize, usize)>
where
    T: Ord,
{
    let n = s.len();
    let mut runs = Vec::new();
    let mut ends = [vec![0u32; n], vec![0u32; n]];
    let mut counts = vec![0usize; n / 2 + 1];
    // Each factor merge skips a whole block. Bound the extra work spent
    // comparing equal symbols, including repeated extensions of one run.
    let mut matches = Matches {
        s,
        budget: 64 * n,
        index: None,
    };
    let mut border = n;
    for i in (0..n).rev() {
        if i + 1 < n && s[i] != s[i + 1] {
            border = i + 1;
        }
        if border > i + 1 && (i == 0 || s[i - 1] != s[i]) {
            runs.push((1, i, border));
            counts[1] += 1;
        }
        if border == n {
            continue;
        }
        // Only one alphabet order can extend past the initial equal letters.
        // The other order has an implicit single-letter factor.
        let descending = s[i] > s[border];
        let end = &mut ends[descending as usize];
        // The first factor of the suffix at i+1 can be merged immediately.
        // Starting afresh after the equal letters would rescan the same factors.
        let mut j = (end[i + 1] as usize).max(i + 2);
        while j < n {
            let k = if end[j] == 0 { j + 1 } else { end[j] as usize };
            let limit = (j - i).min(k - j);
            let h = matches.common(i, j, limit);
            if j + h == k || (i + h < j && (s[i + h] > s[j + h]) != descending) {
                break;
            }
            j = k;
        }
        end[i] = j as u32;
        if j == n {
            continue;
        }
        let p = j - i;
        // The left sibling of s[i..j] in the Lyndon tree is smaller than s[i..j], so this
        // extension is at most the shorter of the two. These lengths sum to O(n log n).
        let mut l = i;
        while l > 0 && i - l < p && s[l - 1] == s[l - 1 + p] {
            l -= 1;
        }
        if i - l == p {
            continue;
        }
        let r = j + matches.common(i, j, n - j);
        // Use the first root in the order where the suffix at r is smaller.
        if r - l >= 2 * p && descending == (r < n && s[r - p] < s[r]) {
            runs.push((p, l, r));
            counts[p] += 1;
        }
    }
    // For each period, distinct runs overlap by less than one period.
    // Their roots and left endpoints are therefore in the same order.
    let mut total = 0;
    for count in &mut counts {
        total += *count;
        *count = total;
    }
    let mut sorted = vec![(0, 0, 0); runs.len()];
    for run in runs {
        counts[run.0] -= 1;
        sorted[counts[run.0]] = run;
    }
    sorted
}

struct Matches<'a, T> {
    s: &'a [T],
    budget: usize,
    index: Option<StringSearch<&'a T>>,
}

impl<T> Matches<'_, T>
where
    T: Ord,
{
    fn common(&mut self, i: usize, j: usize, limit: usize) -> usize {
        let s = self.s;
        if self.budget == 0 {
            let index = self
                .index
                .get_or_insert_with(|| StringSearch::new(s.iter().collect()));
            return index.longest_common_prefix(i..i + limit, j..j + limit);
        }
        let mut h = 0;
        while h + 16 <= limit && s[i + h..i + h + 16] == s[j + h..j + h + 16] {
            h += 16;
        }
        while h < limit && s[i + h] == s[j + h] {
            h += 1;
        }
        self.budget = self.budget.saturating_sub(h);
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, fibonacci_word, sequence_cases},
    };

    #[test]
    fn test_runs() {
        let mut rng = Xorshift::default();
        for s in exhaustive_sequences(0..3, 0..=10)
            .chain(sequence_cases(&mut rng, 0..=u8::MAX, 0..=128))
            .chain([
                fibonacci_word(610),
                [vec![0; 511], vec![1]].concat().repeat(3),
            ])
        {
            let mut expected = Vec::new();
            for p in 1..=s.len() / 2 {
                let mut i = 0;
                while i + p < s.len() {
                    let l = i;
                    while i + p < s.len() && s[i] == s[i + p] {
                        i += 1;
                    }
                    if i - l >= p && !(1..p).any(|q| s[l..i + p - q] == s[l + q..i + p]) {
                        expected.push((p, l, i + p));
                    }
                    i += 1;
                }
            }
            assert_eq!(run_enumerate(&s), expected, "{s:?}");
        }
    }
}
