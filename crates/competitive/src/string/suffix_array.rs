use super::RangeMinimumQuery;
use std::ops::Index;
#[cfg(verus_keep_ghost)]
use verification::*;
#[cfg(verus_keep_ghost)]
use vstd::{prelude::*, std_specs::cmp::PartialEqSpec};

#[cfg_attr(verus_keep_ghost, verus_verify)]
#[cfg_attr(verus_keep_ghost, verifier::allow(autoderive_clone_without_spec))]
#[derive(Clone, Debug)]
pub struct SuffixArray {
    sa: Vec<usize>,
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl SuffixArray {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new<T>(text: &[T]) -> Self
    where
        T: Ord,
    {
        let n = text.len();
        let mut indices: Vec<_> = (0..n).collect();
        indices.sort_unstable_by_key(|&i| &text[i]);
        let mut ranks = vec![0; n];
        let mut alphabet = 0;
        for (rank, &i) in indices.iter().enumerate() {
            if rank > 0 && text[indices[rank - 1]] != text[i] {
                alphabet += 1;
            }
            ranks[i] = alphabet;
        }
        Self {
            sa: sa_is(&ranks, alphabet + 1),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn from_bytes(text: &[u8]) -> Self {
        Self {
            sa: byte_suffixes::<false>(text).0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn number_of_substrings<T>(text: &[T]) -> usize
    where
        T: Ord,
    {
        // Relabelling and reversal preserve the number of distinct substrings.
        // Dense names avoid sorting the positions of a small alphabet.
        let mut bytes = vec![0u8; text.len()];
        let mut at = 0;
        let mut next = 1u8;
        while let Some(symbol) = text.get(at) {
            for (rank, value) in bytes[at..].iter_mut().zip(&text[at..]) {
                *rank |= u8::from(value == symbol) * next;
            }
            let Some(i) = bytes[at..].iter().position(|&r| r == 0) else {
                break;
            };
            at += i;
            if next == u8::MAX {
                return Self::new(text).count_in_order(text);
            }
            next += 1;
        }
        bytes.reverse();
        byte_suffixes::<true>(&bytes).1
    }

    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result@ == self@))]
    pub fn into_inner(self) -> Vec<usize> {
        self.sa
    }

    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires self.valid_for(text@),
        ensures result.0.len() == text.len(), inverse_ranks(self@, result.1@),
            forall|i: int| 0 <= i < result.0.len() ==>
                common_prefix(text@, self@[i] as int, self@[i + 1] as int, result.0@[i] as int),
    ))]
    pub fn lcp_array_with_rank<T>(&self, text: &[T]) -> (Vec<usize>, Vec<usize>)
    where
        T: PartialEq,
    {
        #[cfg(verus_keep_ghost)]
        proof_decl! {
            let ghost keys = choose|keys: Seq<int>| #![auto] key_model(text@, keys) && sorted_suffixes(keys, self@);
        }
        let n = text.len();
        #[cfg(verus_keep_ghost)]
        proof! { empty_suffix_first(keys, self@); }
        let mut rank = vec![0usize; n + 1];
        #[cfg_attr(verus_keep_ghost, verus_spec(cursor =>
            invariant n == text.len(), permutation(self@, n as nat),
                rank.len() == n + 1,
                forall|p: int| 0 <= p < cursor.index() ==> #[trigger] rank@[self@[p] as int] == p,
        ))]
        for i in 0..=n {
            rank[self.sa[i]] = i;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|p: int| 0 <= p <= n implies
                (#[trigger] rank@[p]) < self@.len() && self@[rank@[p] as int] == p by {
                assert(self@.contains(p as usize));
                let r = self@.lemma_contains_to_index(p as usize);
                assert(rank@[p] == r);
            }
            assert(inverse_ranks(self@, rank@));
        }

        let mut h = 0usize;
        let mut lcp_array = vec![0usize; n];
        #[cfg(verus_keep_ghost)]
        proof_decl! {
            let ghost mut successes = 0int;
            let ghost mut failures = 0int;
        }
        #[cfg_attr(verus_keep_ghost, verus_spec(cursor =>
            invariant n == text.len(), n < usize::MAX, T::obeys_eq_spec(),
                key_model(text@, keys), permutation(self@, n as nat), sorted_suffixes(keys, self@),
                inverse_ranks(self@, rank@), self@[0] == n, lcp_array.len() == n,
                h <= n - cursor.index(),
                0 <= successes <= cursor.index() + h,
                0 <= failures <= cursor.index(),
                cursor.index() < n ==> matched(keys, cursor.index(),
                    self@[rank@[cursor.index()] as int - 1] as int, h as int),
                forall|p: int| 0 <= p < cursor.index() ==> #[trigger]
                    longest(keys, self@[rank@[p] as int - 1] as int, p,
                        lcp_array@[rank@[p] as int - 1] as int),
        ))]
        for i in 0..n {
            #[cfg(verus_keep_ghost)]
            proof! { assert(rank@[i as int] > 0); }
            let r = rank[i] - 1;
            let j = self.sa[r];
            #[cfg_attr(verus_keep_ghost, verus_spec(
                invariant n == text.len(), n < usize::MAX, T::obeys_eq_spec(),
                    key_model(text@, keys), i < n, j <= n,
                    matched(keys, i as int, j as int, h as int),
                    0 <= successes <= i + h,
                decreases n - i - h,
            ))]
            while i + h < n && j + h < n && text[i + h] == text[j + h] {
                #[cfg(verus_keep_ghost)]
                proof! {
                    successes = successes + 1;
                    assert(same_at(keys, i as int, j as int, h as int));
                    assert forall|k: int| 0 <= k < h + 1 implies
                        #[trigger] same_at(keys, i as int, j as int, k) by {
                        if k < h { assert(same_at(keys, i as int, j as int, k)); }
                    }
                }
                h += 1;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                if i + h < n && j + h < n { failures = failures + 1; }
                matched_symmetric(keys, i as int, j as int, h as int);
                assert(longest(keys, j as int, i as int, h as int));
                if i + 1 < n { shift_lower_bound(keys, self@, rank@, i as int, h as int); }
            }
            lcp_array[r] = h;
            h = h.saturating_sub(1);
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|r: int| 0 <= r < n implies
                #[trigger] common_prefix(text@, self@[r] as int, self@[r + 1] as int, lcp_array@[r] as int) by {
                let i = self@[r + 1] as int;
                assert(i < n && rank@[i] == r + 1);
                assert(longest(keys, self@[rank@[i] as int - 1] as int, i,
                    lcp_array@[rank@[i] as int - 1] as int));
                assert(longest(keys, self@[r] as int, i, lcp_array@[r] as int));
                assert forall|k: int| 0 <= k < lcp_array@[r] implies
                    #[trigger] text@[self@[r] as int + k].eq_spec(&text@[i + k]) by {
                    assert(same_at(keys, self@[r] as int, i, k));
                }
            }
            #[verifier::proof_note("Given a permutation of all suffix starts sorted lexicographically under keys consistent with text equality, LCP construction returns the exact longest common prefix of every adjacent suffix pair and the exact inverse rank permutation, for arbitrary text lengths including zero")]
            assert(inverse_ranks(self@, rank@));
            #[verifier::proof_note("LCP construction makes at most 2n equality comparisons for text length n; the bound excludes the internal cost of equality and allocation, and termination assumes these called operations terminate")]
            assert(successes + failures <= 2 * n);
        }
        (lcp_array, rank)
    }

    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires self.valid_for(text@),
        ensures result.len() == text.len(),
            forall|i: int| 0 <= i < result.len() ==>
                common_prefix(text@, self@[i] as int, self@[i + 1] as int, result@[i] as int),
    ))]
    pub fn lcp_array<T>(&self, text: &[T]) -> Vec<usize>
    where
        T: PartialEq,
    {
        self.lcp_array_with_rank(text).0
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn count_in_order<T>(&self, text: &[T]) -> usize
    where
        T: PartialEq,
    {
        let n = text.len() as u128;
        let common: u128 = self
            .lcp_array(text)
            .into_iter()
            .map(|len| len as u128)
            .sum();
        usize::try_from(n * (n + 1) / 2 - common).expect("substring count exceeds usize")
    }
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl Index<usize> for SuffixArray {
    type Output = usize;
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures *result == self@[index as int]))]
    fn index(&self, index: usize) -> &Self::Output {
        &self.sa[index]
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    impl View for SuffixArray {
        type V = Seq<usize>;
        closed spec fn view(&self) -> Seq<usize> { self.sa@ }
    }

    impl vstd::std_specs::core::IndexSpecImpl<usize> for SuffixArray {
        open spec fn index_req(&self, index: &usize) -> bool { *index < self@.len() }
    }

    impl SuffixArray {
        pub closed spec fn valid_for<T>(&self, text: Seq<T>) -> bool
            where T: PartialEq,
        {
            &&& T::obeys_eq_spec()
            &&& permutation(self@, text.len())
            &&& exists|keys: Seq<int>| key_model(text, keys) && sorted_suffixes(keys, self@)
        }
    }
}

fn byte_suffixes<const COUNT: bool>(s: &[u8]) -> (Vec<usize>, usize) {
    const BRANCH: u32 = 1 << 31;
    let n = s.len();
    let mut frequency = [0usize; 256];
    for &ch in s {
        frequency[usize::from(ch)] += 1;
    }
    let changes = s.windows(2).filter(|x| x[0] != x[1]).count();
    let largest = *frequency.iter().max().unwrap();
    // A majority symbol or few changes leave large buckets of equal prefixes.
    // When counting over more than six symbols, a share of one quarter is enough.
    if !(1..BRANCH as usize).contains(&n)
        || largest.max(n - changes) > n / 2
        || (COUNT && largest > n / 4 && frequency.iter().filter(|&&f| f != 0).count() > 6)
    {
        let sa = sa_is(s, 256);
        return if COUNT {
            (Vec::new(), SuffixArray { sa }.count_in_order(s))
        } else {
            (sa, 0)
        };
    }
    let mut alphabet = 0;
    let mut codes = [0u16; 256];
    for (code, &f) in codes.iter_mut().zip(&frequency) {
        alphabet += usize::from(f != 0);
        *code = alphabet as u16;
    }
    let bits = alphabet.ilog2() + 1;
    let high_bits = bits * (n.ilog2().min(16) / bits).max(1);
    let mut frequency = vec![0u32; 1 << high_bits];
    let mut key = 0u32;
    for &c in s.iter().rev() {
        key = (key >> bits) | (u32::from(codes[usize::from(c)]) << (high_bits - bits));
        frequency[key as usize] += 1;
    }
    // The bucket supplies the high prefix digits. The packed word keeps the
    // remaining digits and the suffix position.
    let position_bits = n.ilog2() + 1;
    let index_mask = (1u64 << position_bits) - 1;
    let total = high_bits + (64 - position_bits) / bits * bits;
    let shift = total - high_bits;
    let leading: [u8; 65] =
        std::array::from_fn(|i| ((i as u32).saturating_sub(64 - total) / bits) as u8);
    let mut edges = Vec::new();
    let mut next_slot = Vec::new();
    let mut classes = vec![0u32; n];
    let mut lcp_sum = 0u64;
    let mut sa = Vec::new();
    if !COUNT {
        sa.resize(n + 1, 0);
        sa[0] = n;
    }
    {
        let mut offset = 0;
        for count in &mut frequency {
            offset += *count;
            *count = offset;
        }
        let mut sorted = vec![0u64; n];
        let mut key = 0;
        for (i, &c) in s.iter().enumerate().rev() {
            key = (key >> bits) | (u64::from(codes[usize::from(c)]) << (64 - bits));
            let value = key >> (64 - total);
            let cursor = &mut frequency[(value >> shift) as usize];
            *cursor -= 1;
            sorted[*cursor as usize] = (value << position_bits) | i as u64;
        }
        // Zero is the empty suffix. Every encoded first digit is positive.
        let mut previous = 0;
        for (bucket, &start) in frequency.iter().enumerate() {
            let start = start as usize;
            let end = frequency.get(bucket + 1).copied().unwrap_or(n as u32) as usize;
            let bucket_words = &mut sorted[start..end];
            bucket_words.sort_unstable_by_key(|value| value >> position_bits);
            if !COUNT {
                for (start, &word) in sa[start + 1..end + 1].iter_mut().zip(bucket_words.iter()) {
                    *start = (word & index_mask) as usize;
                }
            }
            let mut offset = start + 1;
            for group in bucket_words.chunk_by(|left, right| {
                left >> (position_bits + bits) == right >> (position_bits + bits)
            }) {
                let key = ((bucket as u64) << shift) | (group[0] >> position_bits);
                if COUNT {
                    let diff: u64 = previous ^ key;
                    lcp_sum += u64::from(leading[diff.leading_zeros() as usize]);
                    previous = key;
                }
                if group.len() > 1 {
                    if group[0] >> position_bits == group[group.len() - 1] >> position_bits {
                        let tag = next_slot.len() as u32 + 1;
                        next_slot.push(offset as u32);
                        for &word in group {
                            classes[(word & index_mask) as usize] = tag;
                        }
                    } else {
                        let mut start = offset;
                        for equal in group
                            .chunk_by(|left, right| left >> position_bits == right >> position_bits)
                        {
                            let index = edges.len();
                            edges.push(if COUNT {
                                ((bucket as u64) << shift) | (equal[0] >> position_bits)
                            } else {
                                start as u64
                            });
                            start += equal.len();
                            for &word in equal {
                                let position = (word & index_mask) as usize;
                                classes[position] = BRANCH | index as u32;
                            }
                        }
                    }
                }
                offset += group.len();
            }
        }
    }
    let triangular = n as u64 * (n as u64 + 1) / 2;
    // A prefix with one possible next byte inherits its successor's order.
    // Only branching prefixes need positions in the reduced string.
    let mut names = Vec::new();
    let mut starts = Vec::new();
    for (i, &class) in classes.iter().enumerate() {
        if class >= BRANCH {
            starts.push(i);
            names.push((class - BRANCH) as usize);
        }
    }
    let order = sa_is(&names, edges.len().max(1));
    if !COUNT {
        for &suffix in &order[1..] {
            let position = starts[suffix];
            let offset = &mut edges[names[suffix]];
            sa[*offset as usize] = position;
            *offset += 1;
            let mut i = position;
            while i > 0 {
                let tag = classes[i - 1].wrapping_sub(1) as usize;
                if tag >= next_slot.len() {
                    break;
                }
                i -= 1;
                let offset = &mut next_slot[tag];
                sa[*offset as usize] = i;
                *offset += 1;
            }
        }
        return (sa, 0);
    }
    starts.push(n);
    let m = names.len();
    let mut predecessor = vec![(0u32, 0u32); m];
    for (rank, pair) in order.windows(2).enumerate() {
        predecessor[pair[1]] = (pair[0] as u32, rank as u32 + 1);
    }
    let mut height = 0;
    let mut lcp = vec![0u32; m + 1];
    for (i, (j, rank)) in predecessor.into_iter().enumerate() {
        let j = j as usize;
        while i + height < m && j + height < m && names[i + height] == names[j + height] {
            height += 1;
        }
        let mut bytes = starts[i + height] - starts[i];
        if i + height < m && j + height < m {
            let left = edges[names[i + height]];
            let right = edges[names[j + height]];
            bytes += usize::from(leading[(left ^ right).leading_zeros() as usize]);
        }
        if j < m && (edges[names[i]] ^ edges[names[j]]) >> bits == 0 {
            lcp_sum += bytes as u64;
        }
        lcp[rank as usize] = bytes as u32;
        height = height.saturating_sub(1);
    }

    let rmq = RangeMinimumQuery::new(lcp);
    let mut last_rank = vec![usize::MAX; next_slot.len()];
    for (rank, &suffix) in order.iter().enumerate().skip(1) {
        let position = starts[suffix];
        let mut i = position;
        while i > 0 {
            let tag = classes[i - 1].wrapping_sub(1) as usize;
            if tag >= next_slot.len() {
                break;
            }
            i -= 1;
            let old = std::mem::replace(&mut last_rank[tag], rank + 1);
            if old != usize::MAX {
                lcp_sum += u64::from(rmq.fold(old, rank + 1)) + (position - i) as u64;
            }
        }
    }
    (
        sa,
        usize::try_from(triangular - lcp_sum).expect("substring count exceeds usize"),
    )
}

fn sa_is<T>(text: &[T], alphabet: usize) -> Vec<usize>
where
    T: Copy + Ord + Into<usize>,
{
    let n = text.len();

    let mut ends = vec![0; alphabet];
    for &ch in text {
        ends[ch.into()] += 1;
    }
    let mut total = 1;
    for end in &mut ends {
        total += *end;
        *end = total;
    }

    let mut lms = Vec::with_capacity(n / 3);
    let mut mark = vec![0u64; n.div_ceil(64)];
    let mut ascending = false;
    for i in (1..n).rev() {
        let a = text[i - 1];
        let b = text[i];
        if a > b && ascending {
            lms.push(i);
            mark[i / 64] |= 1 << (i % 64);
        }
        ascending = a < b || (a == b && ascending);
    }
    lms.reverse();
    let mut sa = vec![0; n + 1];
    let mut cursors = ends.clone();
    let mut induce = |sa: &mut [usize], order: &[usize]| {
        sa.fill(0);
        sa[0] = n;
        cursors.copy_from_slice(&ends);
        // SAFETY: Each cursor stays in its symbol bucket. A nonzero live slot denotes
        // a position in 1..=n, or its complement on the reverse sweep.
        unsafe {
            let array = sa.as_mut_ptr();
            let input = text.as_ptr();
            let work = cursors.as_mut_ptr();
            for &i in order.iter().rev() {
                let c = &mut *work.add((*input.add(i)).into());
                *c -= 1;
                *array.add(*c) = i;
            }
            cursors[0] = 1;
            cursors[1..].copy_from_slice(&ends[..alphabet - 1]);
            let work = cursors.as_mut_ptr();
            for r in 0..=n {
                let i = *array.add(r);
                if i != 0 && i <= n {
                    let j = i - 1;
                    let sym = *input.add(j);
                    let c = &mut *work.add(sym.into());
                    *array.add(*c) = if j > 0 && *input.add(j - 1) < sym {
                        !j
                    } else {
                        j
                    };
                    *c += 1;
                }
            }
            cursors.copy_from_slice(&ends);
            let work = cursors.as_mut_ptr();
            for r in (1..=n).rev() {
                let i = *array.add(r);
                if i > n {
                    let j = !i - 1;
                    *array.add(r) = j + 1;
                    let sym = *input.add(j);
                    let c = &mut *work.add(sym.into());
                    *c -= 1;
                    *array.add(*c) = if j > 0 && *input.add(j - 1) <= sym {
                        !j
                    } else {
                        j
                    };
                }
            }
        }
    };
    induce(&mut sa, &lms);
    if lms.len() <= 1 {
        return sa;
    }

    // Consecutive LMS positions are at least two symbols apart.
    let mut names = vec![0usize; n.div_ceil(2)];
    let mut count = 0;
    for i in 1..=n {
        let p = sa[i];
        if mark[p / 64] >> (p % 64) & 1 != 0 {
            sa[count] = p;
            count += 1;
        }
    }
    let mut end = n;
    for &p in lms.iter().rev() {
        names[p / 2] = end - p;
        end = p;
    }
    let mut rank = 0;
    let mut previous = None;
    for &p in &sa[..count] {
        let len = names[p / 2];
        // Only the last LMS substring ends in the implicit sentinel.
        let block = text.get(p..=p + len);
        if previous.is_some_and(|prev| prev != block) {
            rank += 1;
        }
        names[p / 2] = rank;
        previous = Some(block);
    }
    if rank + 1 < count {
        for (i, &p) in lms.iter().enumerate() {
            names[i] = names[p / 2];
        }
        let order = sa_is(&names[..count], rank + 1);
        for (out, &i) in sa[..count].iter_mut().zip(&order[1..]) {
            *out = lms[i];
        }
    }
    lms.copy_from_slice(&sa[..count]);
    induce(&mut sa, &lms);
    sa
}

#[cfg(verus_keep_ghost)]
mod verification {
    use super::*;

    verus! {
        fn constant_text(n: usize, symbol: u8) -> (result: (Vec<usize>, Vec<usize>))
            requires n < usize::MAX,
            ensures result.0.len() == n, result.1.len() == n + 1,
                forall|r: int| 0 <= r < n ==> #[trigger] result.0@[r] == r,
                forall|p: int| 0 <= p <= n ==> #[trigger] result.1@[p] == n - p,
        {
            let text = vec![symbol; n];
            let mut sa = vec![0usize; n + 1];
            for r in 0..=n
                invariant sa.len() == n + 1,
                    forall|k: int| 0 <= k < r ==> #[trigger] sa@[k] == n - k,
            {
                sa[r] = n - r;
            }
            let ghost keys = Seq::new(n as nat, |_: int| 0int);
            proof {
                assert forall|p: usize| p <= n implies #[trigger] sa@.contains(p) by {
                    assert(sa@[n - p] == p);
                }
                assert forall|r: int, s: int| 0 <= r < s < sa.len() implies
                    #[trigger] lex_less(keys, sa@[r] as int, sa@[s] as int) by {
                    constant_order(keys, sa@[r] as int, sa@[s] as int);
                }
                assert(permutation(sa@, n as nat));
                assert(key_model(text@, keys));
                assert(sorted_suffixes(keys, sa@));
            }
            let suffixes = SuffixArray { sa };
            assert(suffixes.valid_for(text@));
            let result = suffixes.lcp_array_with_rank(&text);
            proof {
                assert forall|r: int| 0 <= r < n implies #[trigger] result.0@[r] == r by {
                    assert(common_prefix(text@, suffixes@[r] as int,
                        suffixes@[r + 1] as int, result.0@[r] as int));
                }
                #[verifier::proof_note("For every constant byte string, including the empty string, a concrete descending suffix permutation satisfies the LCP precondition and the actual LCP method returns [0, 1, ..., n - 1] with inverse ranks n - position")]
                assert(result.0.len() == n);
            }
            result
        }

        proof fn constant_order(keys: Seq<int>, a: int, b: int)
            requires 0 <= b < a <= keys.len(),
                forall|i: int| 0 <= i < keys.len() ==> #[trigger] keys[i] == 0,
            ensures lex_less(keys, a, b),
            decreases keys.len() - a,
        {
            if a < keys.len() { constant_order(keys, a + 1, b + 1); }
        }

        pub open spec fn permutation(sa: Seq<usize>, n: nat) -> bool {
            &&& n < usize::MAX
            &&& sa.len() == n + 1
            &&& sa.no_duplicates()
            &&& forall|i: int| 0 <= i < sa.len() ==> #[trigger] sa[i] <= n
            &&& forall|p: usize| p <= n ==> #[trigger] sa.contains(p)
        }

        pub open spec fn inverse_ranks(sa: Seq<usize>, rank: Seq<usize>) -> bool {
            &&& rank.len() == sa.len()
            &&& forall|i: int| 0 <= i < sa.len() ==>
                #[trigger] sa[i] < rank.len() && rank[sa[i] as int] == i
            &&& forall|p: int| 0 <= p < rank.len() ==>
                #[trigger] rank[p] < sa.len() && sa[rank[p] as int] == p
        }

        pub open spec fn key_model<T>(text: Seq<T>, keys: Seq<int>) -> bool
            where T: PartialEq,
        {
            keys.len() == text.len() && forall|i: int, j: int|
                0 <= i < text.len() && 0 <= j < text.len() ==>
                    #[trigger] text[i].eq_spec(&text[j]) == (keys[i] == keys[j])
        }

        pub open spec fn lex_less(keys: Seq<int>, left: int, right: int) -> bool
            recommends 0 <= left <= keys.len(), 0 <= right <= keys.len(),
            decreases keys.len() - left,
        {
            if left >= keys.len() { right < keys.len() }
            else if right >= keys.len() { false }
            else { keys[left] < keys[right]
                || (keys[left] == keys[right] && lex_less(keys, left + 1, right + 1)) }
        }

        pub open spec fn sorted_suffixes(keys: Seq<int>, sa: Seq<usize>) -> bool {
            forall|i: int, j: int| 0 <= i < j < sa.len() ==>
                #[trigger] lex_less(keys, sa[i] as int, sa[j] as int)
        }

        pub open spec fn same_at(keys: Seq<int>, a: int, b: int, k: int) -> bool {
            keys[a + k] == keys[b + k]
        }

        pub open spec fn matched(keys: Seq<int>, a: int, b: int, h: int) -> bool {
            &&& 0 <= a <= keys.len()
            &&& 0 <= b <= keys.len()
            &&& 0 <= h <= keys.len() - a
            &&& h <= keys.len() - b
            &&& forall|k: int| 0 <= k < h ==> #[trigger] same_at(keys, a, b, k)
        }

        pub open spec fn longest(keys: Seq<int>, a: int, b: int, h: int) -> bool {
            matched(keys, a, b, h) && (a + h == keys.len() || b + h == keys.len()
                || keys[a + h] != keys[b + h])
        }

        pub open spec fn common_prefix<T>(text: Seq<T>, a: int, b: int, h: int) -> bool
            where T: PartialEq,
        {
            &&& 0 <= a <= text.len()
            &&& 0 <= b <= text.len()
            &&& 0 <= h <= text.len() - a
            &&& h <= text.len() - b
            &&& forall|k: int| 0 <= k < h ==> #[trigger] text[a + k].eq_spec(&text[b + k])
            &&& a + h == text.len() || b + h == text.len() || !text[a + h].eq_spec(&text[b + h])
        }

        pub proof fn empty_suffix_first(keys: Seq<int>, sa: Seq<usize>)
            requires permutation(sa, keys.len()), sorted_suffixes(keys, sa),
            ensures sa[0] == keys.len(),
        {
            let n = keys.len();
            assert(sa.contains(n as usize));
            let i = sa.lemma_contains_to_index(n as usize);
            if i > 0 { assert(lex_less(keys, sa[0] as int, n as int)); }
        }

        pub proof fn matched_symmetric(keys: Seq<int>, a: int, b: int, h: int)
            requires matched(keys, a, b, h),
            ensures matched(keys, b, a, h),
        {
            assert forall|k: int| 0 <= k < h implies #[trigger] same_at(keys, b, a, k) by {
                assert(same_at(keys, a, b, k));
            }
        }

        proof fn lex_asymmetric(keys: Seq<int>, a: int, b: int)
            requires 0 <= a <= keys.len(), 0 <= b <= keys.len(),
            ensures !(lex_less(keys, a, b) && lex_less(keys, b, a)),
            decreases keys.len() - a,
        {
            if a < keys.len() && b < keys.len() && keys[a] == keys[b] {
                lex_asymmetric(keys, a + 1, b + 1);
            }
        }

        proof fn prefix_interval(keys: Seq<int>, a: int, b: int, c: int, h: int)
            requires matched(keys, a, c, h), 0 <= b <= keys.len(),
                lex_less(keys, a, b), lex_less(keys, b, c),
            ensures matched(keys, b, c, h),
            decreases h,
        {
            if h > 0 {
                assert(same_at(keys, a, c, 0));
                assert(keys[a] == keys[c]);
                assert(b < keys.len() && keys[a] == keys[b]);
                assert forall|k: int| 0 <= k < h - 1 implies
                    #[trigger] same_at(keys, a + 1, c + 1, k) by {
                    assert(same_at(keys, a, c, k + 1));
                }
                prefix_interval(keys, a + 1, b + 1, c + 1, h - 1);
                assert forall|k: int| 0 <= k < h implies
                    #[trigger] same_at(keys, b, c, k) by {
                    if k > 0 { assert(same_at(keys, b + 1, c + 1, k - 1)); }
                }
            }
        }

        pub proof fn shift_lower_bound(keys: Seq<int>, sa: Seq<usize>, rank: Seq<usize>, i: int, h: int)
            requires permutation(sa, keys.len()), sorted_suffixes(keys, sa), inverse_ranks(sa, rank),
                sa[0] == keys.len(), 0 <= i < keys.len() - 1,
                matched(keys, i, sa[rank[i] as int - 1] as int, h),
            ensures matched(keys, i + 1, sa[rank[i + 1] as int - 1] as int,
                if h > 0 { h - 1 } else { 0int }),
        {
            assert(rank[i] > 0 && rank[i + 1] > 0);
            let j = sa[rank[i] as int - 1] as int;
            let next = sa[rank[i + 1] as int - 1] as int;
            if h > 1 {
                assert(same_at(keys, i, j, 0));
                assert(keys[i] == keys[j]);
                assert(lex_less(keys, j, i));
                assert(lex_less(keys, j + 1, i + 1));
                if rank[j + 1] >= rank[i + 1] {
                    if rank[j + 1] == rank[i + 1] { assert(j + 1 == i + 1); }
                    else {
                        assert(lex_less(keys, i + 1, j + 1));
                        lex_asymmetric(keys, i + 1, j + 1);
                    }
                }
                assert forall|k: int| 0 <= k < h - 1 implies
                    #[trigger] same_at(keys, j + 1, i + 1, k) by {
                    assert(same_at(keys, i, j, k + 1));
                }
                if rank[j + 1] < rank[i + 1] - 1 {
                    assert(lex_less(keys, j + 1, next));
                    assert(lex_less(keys, next, i + 1));
                    prefix_interval(keys, j + 1, next, i + 1, h - 1);
                } else { assert(next == j + 1); }
                matched_symmetric(keys, next, i + 1, h - 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use crate::tools::testutil::{exhaustive_sequences, sequence_cases};

    fn check_number_of_substrings<T>(text: &[T], order: &[usize])
    where
        T: Ord,
    {
        let expected: usize = order
            .windows(2)
            .map(|pair| {
                let left = &text[pair[0]..];
                let right = &text[pair[1]..];
                right.len() - left.iter().zip(right).take_while(|(a, b)| a == b).count()
            })
            .sum();
        assert_eq!(SuffixArray::number_of_substrings(text), expected);
    }

    #[test]
    fn test_suffix_array() {
        let mut rng = Xorshift::default();
        let alphabets = [255, 256, 257].map(|n| (0..8 * n).map(|i| 1000 + i * 137 % n).collect());
        for s in sequence_cases(&mut rng, 0..=19, 0..=4_096).chain(alphabets) {
            let n = s.len();
            let sa = SuffixArray::new(&s);
            let mut suffixes: Vec<_> = (0..=n).collect();
            suffixes.sort_unstable_by_key(|&i| &s[i..]);
            assert_eq!(sa.sa, suffixes);
            check_number_of_substrings(&s, &suffixes);
        }
    }

    #[test]
    fn test_lcp_array() {
        let mut rng = Xorshift::default();
        for s in sequence_cases(&mut rng, 0..=19, 0..=3_072) {
            let n = s.len();
            let suffix_array = SuffixArray::new(&s);
            let (lcp_array, rank) = suffix_array.lcp_array_with_rank(&s);
            assert_eq!(rank.len(), s.len() + 1);
            let mut sa: Vec<_> = (0..=n).collect();
            sa.sort_unstable_by_key(|&i| &s[i..]);
            for (i, &pos) in sa.iter().enumerate() {
                assert_eq!(suffix_array[i], pos);
            }
            if n == 0 {
                assert!(lcp_array.is_empty());
                continue;
            }
            for i in 1..=n {
                let h = s[sa[i - 1]..]
                    .iter()
                    .zip(s[sa[i]..].iter())
                    .take_while(|(a, b)| a == b)
                    .count();
                assert_eq!(lcp_array[i - 1], h);
            }
        }
    }

    #[test]
    fn test_byte_suffixes() {
        let mut rng = Xorshift::default();
        let repeated: Vec<_> = rng.random_iter(0..=u8::MAX).take(257).collect();
        let inputs = exhaustive_sequences([0, 128, 255], 0..=7)
            .chain(sequence_cases(&mut rng, 0..=u8::MAX, 0..=2048))
            .chain([
                repeated.repeat(3),
                [repeated.clone(), vec![0; 512], repeated].concat(),
            ]);
        for text in inputs {
            let mut order: Vec<_> = (0..=text.len()).collect();
            order.sort_unstable_by_key(|&i| &text[i..]);
            assert_eq!(SuffixArray::from_bytes(&text).sa, order);
            check_number_of_substrings(&text, &order);
        }
    }
}
