use super::{BitSet, gcd};
use std::{
    cmp::Reverse,
    collections::VecDeque,
    mem::{replace, swap, take},
    ops::Range,
};

/// Subset sums of the inserted weights. Each insertion is used at most once.
#[derive(Debug, Clone)]
pub struct SubsetSumProblem {
    limit: usize,
    scale: usize,
    upper: usize,
    dp: BitSet,
    layout: Option<Columns>,
    pending: Vec<usize>,
}

impl SubsetSumProblem {
    /// The limit is inclusive. Use usize::MAX for all sums.
    /// Takes one bit per sum up to the smaller of the limit and the total weight.
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            dp: BitSet::ones(1),
            scale: 1,
            upper: 0,
            layout: None,
            pending: Vec::new(),
        }
    }

    pub fn insert(&mut self, weight: usize) {
        if weight != 0 && weight <= self.limit {
            self.upper = self.upper.saturating_add(weight);
            self.pending.push(weight);
        }
    }

    pub fn extend<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = usize>,
    {
        let empty = self.upper == 0;
        let iter = iter.into_iter();
        let n = iter.size_hint().0;
        // Only count the entire range when it is smaller than the batch.
        let dense = self.limit < n;
        let slots = if dense { self.limit + 1 } else { n.min(4096) };
        let mut counts = vec![0usize; slots];
        for w in iter {
            if w < counts.len() {
                counts[w] += 1;
            } else if !dense {
                self.insert(w);
            }
        }
        if empty && self.limit != usize::MAX {
            let mut end = 0usize;
            for (w, &c) in counts.iter().enumerate().skip(1) {
                if w > end + 1 {
                    break;
                }
                end = end.saturating_add(w.saturating_mul(c));
                if end >= self.limit {
                    self.dp = BitSet::ones(self.limit + 1);
                    self.pending.clear();
                    self.upper = self.limit;
                    return;
                }
            }
        }
        // Doubling a weight can break a shared nonzero residue. Defer pairing
        // sparse small weights until the period is known from the whole batch.
        let mut small = counts
            .iter()
            .enumerate()
            .skip(1)
            .filter_map(|(w, &c)| (c != 0).then_some(w));
        let preserve = !dense
            && self.pending.len() > n / 2
            && small.clone().count() <= counts.len() / 16
            && small
                .next()
                .is_some_and(|x| small.next().is_none_or(|y| y % x != 0));
        for (w, c) in counts.into_iter().enumerate().skip(1) {
            if c == 0 {
                continue;
            }
            if preserve {
                self.upper = self.upper.saturating_add(w.saturating_mul(c));
                self.pending.extend(std::iter::repeat_n(w, c));
            } else {
                self.insert_limitation(w, c);
            }
        }
    }

    pub fn insert_limitation(&mut self, weight: usize, count: usize) {
        if let Some(max_count) = self.limit.checked_div(weight) {
            for k in blocks(count.min(max_count)) {
                self.insert(weight * k);
            }
        }
    }

    pub fn extend_limitation<I>(&mut self, iter: I)
    where
        I: IntoIterator<Item = (usize, usize)>,
    {
        for (weight, count) in iter {
            self.insert_limitation(weight, count);
        }
    }

    pub fn contains(&mut self, sum: usize) -> bool {
        if sum > self.limit || sum > self.upper {
            return false;
        }
        if !self.pending.is_empty() {
            if self.reachable(sum) {
                return true;
            }
            let mut a = take(&mut self.pending);
            self.apply(&mut a);
            a.clear();
            self.pending = a;
        }
        self.reachable(sum)
    }

    fn reachable(&self, sum: usize) -> bool {
        if !sum.is_multiple_of(self.scale) {
            return false;
        }
        let sum = sum / self.scale;
        if let Some(layout) = &self.layout {
            sum <= layout.sum && self.dp.get(layout.pos(sum))
        } else {
            sum < self.dp.len() && self.dp.get(sum)
        }
    }

    fn apply(&mut self, a: &mut Vec<usize>) {
        if let Some(layout) = self.layout.take() {
            let end = layout.sum.min(self.limit / self.scale);
            self.dp = (0..=end).map(|x| self.dp.get(layout.pos(x))).collect();
        }
        if self.scale > 1 {
            let mut dp = BitSet::new((self.dp.len() - 1) * self.scale + 1);
            for i in self.dp.iter_ones() {
                dp.set(i * self.scale, true);
            }
            self.dp = dp;
            self.scale = 1;
        }
        let mut upper = self.dp.len() - 1;
        if upper == 0 {
            let scale = divisor(a.iter().copied());
            if scale > 1 {
                self.scale = scale;
                for x in a.iter_mut() {
                    *x /= scale;
                }
            }
        }
        let limit = self.limit / self.scale;
        if upper == 0 && a.iter().all(|&x| x > limit / 2) {
            self.dp.resize(limit + 1);
            for &x in a.iter() {
                self.dp.set(x, true);
            }
            return;
        }
        if upper == 0 && a.len() > 8192 && limit < usize::MAX / 4 {
            // A light prefix can fill the whole table. Keep the sort sublinear
            // in the batch size when it cannot.
            let k = a.len().isqrt() * 16;
            let (small, _, _) = a.select_nth_unstable(k);
            small.sort_unstable();
            let m = small.iter().copied().fold(0usize, usize::saturating_add);
            if m >= limit
                && let Some(bits) = interval(small, limit, m)
                && bits.words()[small[k - 1] / 64..]
                    .iter()
                    .rev()
                    .skip(1)
                    .all(|&v| v == !0)
                && bits.words().last().unwrap().count_ones() as usize == limit % 64 + 1
            {
                self.dp = bits;
                return;
            }
        }
        let pitch = if a.len() > 2 { group(a, limit) } else { 1 };
        let total = a.iter().fold(upper, |s, &x| s.saturating_add(x));
        let cap = total.min(limit);
        if upper == 0
            && let Some(bits) = interval(a, cap, total)
        {
            self.dp = bits;
            return;
        }
        // Truncation loses complement symmetry. Use it only when the
        // discarded part outweighs the extra work tracking open words.
        let clipped = total > limit.saturating_mul(3);
        if upper == 0 && (clipped || a.len() > 256) {
            self.dp = if clipped {
                let (dp, layout) = truncated(a, cap, pitch, true, |_, _, _| {});
                self.layout = layout;
                dp
            } else if let Some(layout) = Columns::detect(a, total) {
                let dp = layout.solve(a, usize::MAX, |_, _, _| {}).unwrap();
                self.layout = Some(layout);
                dp
            } else {
                // Spread the first shifts across the range to avoid a narrow frontier.
                let n = a.len();
                for i in 0..16 {
                    a.swap(i, (n - 1) * i / 15);
                }
                build(a, total, |_, _, _| {})
            };
            if self.layout.is_none() {
                // Clear the padding that marks sums above the limit.
                self.dp.resize(cap + 1);
            }
        } else {
            for &w in a.iter() {
                upper = upper.saturating_add(w).min(cap);
                self.dp.resize(upper + 1);
                self.dp.shl_bitor_assign(w);
            }
        }
    }
}

/// Finds the shortest input prefix that can form each sum.
#[derive(Debug, Clone)]
pub struct PrefixSubsetSum<'a> {
    weights: &'a [usize],
    times: Table,
}

impl<'a> PrefixSubsetSum<'a> {
    /// Requires fewer than u32::MAX weights and space for the full range of sums.
    pub fn new(weights: &'a [usize]) -> Self {
        assert!(weights.len() < u32::MAX as usize);
        let sum = total(weights);
        let times = if weights.len() < u16::MAX as usize {
            prefix(weights, sum, 0u16, |t| !(t as u16)).map(Table::Short)
        } else {
            prefix(weights, sum, 0u32, |t| !(t as u32)).map(Table::Wide)
        }
        .unwrap_or_else(|| Table::new(weights, sum, sum, false));
        Self { weights, times }
    }

    pub fn contains(&self, sum: usize) -> bool {
        self.shortest_prefix(sum).is_some()
    }

    /// Length of the shortest prefix that can make this sum.
    #[inline]
    pub fn shortest_prefix(&self, sum: usize) -> Option<usize> {
        // A direct lookup in the common short table avoids dispatching
        // on the layout inside a sequential scan of the sums.
        if let Table::Short(times) = &self.times {
            return Table::short_time(times, sum);
        }
        self.times.get(sum)
    }

    /// Increasing zero-based indices from the shortest possible prefix.
    pub fn restore(&self, mut sum: usize) -> Option<Vec<usize>> {
        let mut ids = Vec::new();
        while sum != 0 {
            let j = self.shortest_prefix(sum)? - 1;
            ids.push(j);
            sum -= self.weights[j];
        }
        ids.reverse();
        Some(ids)
    }
}

/// Tests reachability and returns one subset of the original indices.
/// Requires the sum S to fit in usize. A table uses O(n + S) space and O(1)
/// time for membership. For S > 2^28 and few weights, splitting the input
/// can use less space, at the cost of O(2^(n/2)) time per query.
#[derive(Debug, Clone)]
pub struct UnorderedSubsetSum {
    scale: usize,
    order: Vec<usize>,
    ranges: Vec<Range<usize>>,
    data: Subsets,
}

impl UnorderedSubsetSum {
    pub fn new(weights: &[usize]) -> Self {
        let scale = divisor(weights.iter().copied()).max(1);
        let mut order = eligible(weights, usize::MAX);
        order.sort_unstable_by_key(|&i| weights[i]);
        let sum = total(weights) / scale;
        let (weights, ranges) = bundles(weights, usize::MAX, scale, &order);
        let data = if sum > 1 << 28 && prefer_halves(weights.len(), sum / 32) {
            Subsets::Halves(Halves::new(&weights, usize::MAX))
        } else {
            Subsets::new(weights, usize::MAX / scale)
        };
        Self {
            scale,
            order,
            ranges,
            data,
        }
    }

    pub fn contains(&self, sum: usize) -> bool {
        if !sum.is_multiple_of(self.scale) {
            return false;
        }
        let sum = sum / self.scale;
        match &self.data {
            Subsets::Halves(halves) => halves.best(sum).0 == sum,
            Subsets::Layers(states) => {
                let bits = states.last().unwrap();
                sum < bits.len() && bits.get(sum)
            }
            Subsets::Table {
                times, coverage, ..
            } => {
                if let Some(Coverage { sum: all, edge, .. }) = *coverage {
                    if sum > all {
                        return false;
                    }
                    let x = sum.min(all - sum);
                    return x >= edge || times.get(x).is_some();
                }
                times.get(sum).is_some()
            }
        }
    }

    /// A set of distinct zero-based indices, in arbitrary order.
    pub fn restore(&self, mut sum: usize) -> Option<Vec<usize>> {
        if !sum.is_multiple_of(self.scale) {
            return None;
        }
        sum /= self.scale;
        let (order, ranges) = (&self.order, &self.ranges);
        match &self.data {
            Subsets::Layers(states) => {
                let last = states.last().unwrap();
                if sum >= last.len() || !last.get(sum) {
                    return None;
                }
                let mut out = Vec::new();
                for (s, r) in states.windows(2).zip(ranges).rev() {
                    if sum >= s[0].len() || !s[0].get(sum) {
                        sum -= s[1].len() - s[0].len();
                        out.extend_from_slice(&order[r.clone()]);
                    }
                }
                Some(out)
            }
            Subsets::Halves(halves) => {
                let (best, mask) = halves.best(sum);
                (best == sum).then(|| expand(mask, ranges, order))
            }
            Subsets::Table {
                weights,
                times,
                coverage,
            } => {
                let mut out = Vec::new();
                if let Some(Coverage {
                    sum: all,
                    edge,
                    top,
                    cut,
                }) = *coverage
                {
                    if sum > all - edge {
                        sum = all.checked_sub(sum)?;
                        let mut j = weights.len();
                        while sum != 0 {
                            let i = times.get(sum)? - 1;
                            for range in &ranges[i + 1..j] {
                                out.extend_from_slice(&order[range.clone()]);
                            }
                            j = i;
                            sum -= weights[i];
                        }
                        for range in &ranges[..j] {
                            out.extend_from_slice(&order[range.clone()]);
                        }
                        return Some(out);
                    }
                    for i in (cut..weights.len()).rev() {
                        if sum <= top {
                            break;
                        }
                        if weights[i] > sum - edge {
                            continue;
                        }
                        sum -= weights[i];
                        out.extend_from_slice(&order[ranges[i].clone()]);
                    }
                }
                while sum != 0 {
                    let i = times.get(sum)? - 1;
                    out.extend_from_slice(&order[ranges[i].clone()]);
                    sum -= weights[i];
                }
                Some(out)
            }
        }
    }

    fn bounded(input: &[usize], max_sum: usize, scale: usize, order: Vec<usize>) -> Self {
        let (weights, ranges) = bundles(input, max_sum, scale, &order);
        Self {
            scale,
            order,
            ranges,
            data: Subsets::new(weights, max_sum / scale),
        }
    }
}

/// Maximum sum at most limit and zero-based indices attaining it in any order.
/// Requires O(n + limit) space. With few eligible items and a large limit,
/// may use O(2^(n/2)) time and space instead.
pub fn max_subset_sum(weights: &[usize], limit: usize) -> (usize, Vec<usize>) {
    let mut left = limit;
    let mut greedy = Vec::new();
    let mut count = 0;
    let mut s = 0usize;
    let mut g = 0u64;
    let mut min = usize::MAX;
    let mut max = 0;
    for (i, &x) in weights.iter().enumerate() {
        if x == 0 || x > limit {
            continue;
        }
        count += 1;
        min = min.min(x);
        max = max.max(x);
        s = s.saturating_add(x);
        if g != 1 && (g == 0 || !x.is_multiple_of(g as usize)) {
            g = gcd(g, x as u64);
        }
        if x <= left {
            left -= x;
            greedy.push(i);
        }
    }
    if count == greedy.len() || left < g as usize {
        return (limit - left, greedy);
    }
    let scale = g as usize;
    let limit = limit - limit % scale;
    left -= left % scale;
    let mut k = limit / min;
    let guaranteed = limit / max;
    if k <= guaranteed.saturating_add(2) {
        let mut ids = eligible(weights, limit);
        // Test the largest feasible size when only a few sizes are undecided.
        if k > guaranteed {
            k = k.min(ids.len());
            ids.select_nth_unstable_by_key(k - 1, |&i| weights[i]);
            let lightest = ids[..k]
                .iter()
                .try_fold(0usize, |s, &i| s.checked_add(weights[i]));
            if lightest == Some(limit) {
                ids.truncate(k);
                return (limit, ids);
            }
            if lightest.is_none_or(|sum| sum > limit) {
                k -= 1;
            }
        }
        if k <= guaranteed {
            ids.select_nth_unstable_by_key(k, |&i| Reverse(weights[i]));
            ids.truncate(k);
            return (ids.iter().map(|&i| weights[i]).sum(), ids);
        }
    }
    let can_adjust = count > 32 && limit <= isize::MAX as usize / 3;
    if can_adjust {
        let sample = &weights[weights.len() / 4..];
        let pitch = spacing(sample[..16].iter().copied());
        if pitch > 1
            && let Some(answer) = residue_sum(weights, limit, k, pitch, sample[0] % pitch)
        {
            return answer;
        }
        let mut ids = Vec::new();
        if adjust(weights, limit, limit, &mut ids) {
            return (limit, ids);
        }
    }
    let mut j = 0;
    let mut slots = vec![usize::MAX; (greedy.len().next_power_of_two() * 4).min(65536)];
    let mask = slots.len() - 1;
    for (i, &x) in weights.iter().enumerate() {
        if greedy.get(j) == Some(&i) {
            slots[x & mask] = j;
            j += 1;
        } else if x > left {
            let z = x - left;
            let pos = slots[z & mask];
            if pos != usize::MAX && weights[greedy[pos]] == z {
                greedy[pos] = i;
                return (limit, greedy);
            }
        }
    }
    if can_adjust && adjust(weights, limit, left, &mut greedy) {
        return (limit, greedy);
    }
    let mut order = eligible(weights, limit);
    order.sort_unstable_by_key(|&i| weights[i]);
    if let Some(answer) = cardinality(weights, &order, limit) {
        return answer;
    }
    let complement = s != usize::MAX && s - limit + left < limit;
    let size = if complement { s - limit + left } else { limit };
    if order
        .chunk_by(|&i, &j| weights[i] == weights[j])
        .nth(usize::BITS as usize)
        .is_none()
    {
        let (bundled, ranges) = bundles(weights, limit, scale, &order);
        if prefer_halves(bundled.len(), size / scale / 16) {
            let limit = limit / scale;
            let (sum, mask) = Halves::new(&bundled, limit).best(limit);
            return (sum * scale, expand(mask, &ranges, &order));
        }
    }
    if count >= 128 && s <= limit.saturating_mul(3) && s < usize::MAX {
        // Leave about one quarter of the total for the table. Only an
        // exact hit certifies optimality after fixing the heavier items.
        let mut cut = 0;
        let mut sum = 0;
        while sum < s / 4 {
            sum += weights[order[cut]];
            cut += 1;
        }
        let (light, heavy) = order.split_at(cut);
        let mut chosen = Vec::new();
        let mut goal = limit;
        let mut remaining = s;
        for &i in heavy.iter().rev() {
            if goal >= remaining / 2 && weights[i] <= goal {
                chosen.push(i);
                goal -= weights[i];
            }
            remaining -= weights[i];
        }
        if goal <= remaining {
            let trial = UnorderedSubsetSum::bounded(weights, goal, scale, light.to_vec());
            if let Some(mut ids) = trial.restore(goal) {
                ids.extend(chosen);
                return (limit, ids);
            }
        }
    }
    // The greedy solution bounds the weight to discard. Every improvement
    // discards at least s - limit and at most that bound.
    if complement {
        let gap = s - limit;
        let table = UnorderedSubsetSum::bounded(weights, gap + left, scale, order);
        let x = (gap / scale..=(gap + left) / scale)
            .map(|x| x * scale)
            .find(|&x| table.contains(x))
            .unwrap();
        let mut omit = vec![false; weights.len()];
        for i in table.restore(x).unwrap() {
            omit[i] = true;
        }
        let mut chosen = eligible(weights, limit);
        chosen.retain(|&i| !omit[i]);
        return (s - x, chosen);
    }
    let table = UnorderedSubsetSum::bounded(weights, limit, scale, order);
    let x = (1..=limit / scale)
        .rev()
        .map(|x| x * scale)
        .find(|&x| table.contains(x))
        .unwrap_or(0);
    (x, table.restore(x).unwrap())
}

#[derive(Debug, Clone)]
enum Subsets {
    Layers(Vec<BitSet>),
    Halves(Halves),
    Table {
        weights: Vec<usize>,
        times: Table,
        coverage: Option<Coverage>,
    },
}

impl Subsets {
    fn new(weights: Vec<usize>, max_sum: usize) -> Self {
        let sum = weights.iter().fold(0usize, |s, &x| s.saturating_add(x));
        // A bitset for each prefix replaces the 16-bit times. Accept up to
        // 20 bits per sum over all prefixes.
        if weights.len() <= 64
            && sum <= max_sum
            && sum != usize::MAX
            && weights
                .iter()
                .enumerate()
                .map(|(i, &x)| x as u128 * (weights.len() - i) as u128)
                .sum::<u128>()
                <= 20 * sum as u128
        {
            let mut states = vec![BitSet::ones(1)];
            for &x in &weights {
                let prev = states.last().unwrap();
                let mut next = BitSet::new(prev.len() + x);
                next.words_mut()[..prev.words().len()].copy_from_slice(prev.words());
                next.shl_bitor_assign(x);
                states.push(next);
            }
            return Self::Layers(states);
        }
        // A long probe needs a second pass for witnesses. Only pay for
        // it when the uncovered edges are a small part of the total.
        let (times, coverage) = if sum <= max_sum
            && sum != usize::MAX
            && let Some((mut dp, edge, cut)) = middle(&weights, sum / 2, sum, 256)
            && (cut <= 128 || edge <= sum / 8)
        {
            let top = dp.len() - 1 - edge;
            let table = if weights.len() < u16::MAX as usize {
                Table::Short(cover(&weights, &mut dp, edge, cut, 0u16, |t| !(t as u16)))
            } else {
                Table::Wide(cover(&weights, &mut dp, edge, cut, 0u32, |t| !t))
            };
            (
                table,
                Some(Coverage {
                    sum,
                    edge,
                    top,
                    cut,
                }),
            )
        } else {
            (Table::new(&weights, sum, max_sum, true), None)
        };
        Self::Table {
            weights,
            times,
            coverage,
        }
    }
}

#[derive(Debug, Clone)]
struct Coverage {
    sum: usize,
    edge: usize,
    top: usize,
    cut: usize,
}

// Once the middle is full, adding x extends it by x if the two intervals
// touch. Only smaller sums need additional witnesses. The upper edge is
// obtained by complementing the subset at the lower edge.
fn cover<T>(
    a: &[usize],
    dp: &mut BitSet,
    edge: usize,
    cut: usize,
    never: T,
    time: impl Fn(u32) -> T,
) -> Vec<T>
where
    T: Copy,
{
    let m = dp.len() - 1;
    let bits = dp.words_mut();
    let mut first = vec![never; m + 1];
    first[0] = time(0);
    build(&a[..cut], m, |t, k, d| {
        record_word(&mut first, k, d, time(t))
    });
    for (i, &w) in a
        .iter()
        .enumerate()
        .skip(cut)
        .take_while(|&(_, &w)| w < edge)
    {
        for k in (w / 64..edge / 64).rev() {
            let d = difference(bits, k, w / 64, w % 64);
            if d != 0 {
                bits[k] |= d;
                record_word(&mut first, k, d, time(i as u32 + 1));
            }
        }
    }
    first
}

fn eligible(input: &[usize], limit: usize) -> Vec<usize> {
    (0..input.len())
        .filter(|&i| input[i] != 0 && input[i] <= limit)
        .collect()
}

// Equal weights are merged into bundles of 1, 2, 4, ... items plus a rest.
// Each range lists the positions of its items in the sorted order.
fn bundles(
    input: &[usize],
    max_sum: usize,
    scale: usize,
    order: &[usize],
) -> (Vec<usize>, Vec<Range<usize>>) {
    let mut bundles = Vec::new();
    let mut start = 0;
    for run in order.chunk_by(|&i, &j| input[i] == input[j]) {
        let weight = input[run[0]];
        let mut offset = start;
        for k in blocks(run.len().min(max_sum / weight)) {
            bundles.push((weight * k / scale, offset..offset + k));
            offset += k;
        }
        start += run.len();
    }
    bundles.sort_unstable_by_key(|p| p.0);
    bundles.into_iter().unzip()
}

fn spacing(mut values: impl Iterator<Item = usize>) -> usize {
    let mut prev = values.next().unwrap();
    divisor(values.map(|x| replace(&mut prev, x).abs_diff(x)))
}

fn divisor(values: impl Iterator<Item = usize>) -> usize {
    let mut g = 0u64;
    for x in values {
        if g != 0 && x.is_multiple_of(g as usize) {
            continue;
        }
        g = gcd(g, x as u64);
        if g == 1 {
            break;
        }
    }
    g as usize
}

// Keep one or two copies of x so every count is still possible after
// pairing the other copies. Both input queues stay sorted.
fn group(a: &mut Vec<usize>, cap: usize) -> usize {
    if cap <= a.len().saturating_mul(6) {
        let mut counts = vec![0u32; cap + 1];
        for x in a.drain(..) {
            counts[x] += 1;
        }
        for x in 1..=cap {
            let count = counts[x];
            if count == 0 {
                continue;
            }
            if count > 2 && x <= cap / 2 {
                counts[2 * x] += (count - 1) / 2;
            }
            a.extend(std::iter::repeat_n(x, 2 - count as usize % 2));
        }
        return 1;
    }
    a.sort_unstable();
    // Pairing doubles residues. Estimate the period before that happens
    // from the first distinct weights, allowing two interleaved progressions.
    let mut pitch = 1;
    let mut distinct = a.chunk_by(|x, y| x == y).map(|w| w[0]).skip(1);
    if let (Some(y), Some(z)) = (distinct.next(), distinct.next()) {
        for p in [y - a[0], z - a[0]] {
            if (7..=4096).contains(&p)
                && p <= cap / 128
                && distinct
                    .clone()
                    .take(64)
                    .all(|x| (x - a[0]).is_multiple_of(p) || (x - y).is_multiple_of(p))
            {
                pitch = p;
                break;
            }
        }
    }
    let mut made = VecDeque::new();
    let mut i = 0;
    let mut w = 0;
    while let Some(x) = a.get(i).into_iter().chain(made.front()).copied().min() {
        let start = i;
        while i < a.len() && a[i] == x {
            i += 1;
        }
        let mut count = i - start;
        while made.front() == Some(&x) {
            made.pop_front();
            count += 1;
        }
        let keep = 2 - (count & 1);
        a[w..w + keep].fill(x);
        w += keep;
        if count > 2 && x <= cap / 2 {
            made.extend(std::iter::repeat_n(x * 2, (count - 1) / 2));
        }
    }
    a.truncate(w);
    pitch
}

fn fringe(a: &[usize]) -> (usize, usize, u64) {
    let mut bits = 1u64;
    let mut m = 0;
    let mut i = 0;
    while i < a.len() && a[i] < 64 - m {
        bits |= bits << a[i];
        m += a[i];
        i += 1;
    }
    let holes = !bits & ((1u64 << (m / 2 + 1)) - 1);
    (i, m, holes)
}

// When [edge,m-edge] is full, shifting by x preserves a full middle
// if the two intervals touch. A sorted suffix can stop at the query cap.
fn spans(a: &[usize], mut m: usize, edge: usize, cap: usize, min: usize) -> bool {
    if edge > m / 2 {
        return false;
    }
    for &x in a {
        if x < min || x > m - 2 * edge + 1 {
            return false;
        }
        m = m.saturating_add(x);
        if m - edge >= cap {
            break;
        }
    }
    true
}

fn middle(
    a: &[usize],
    max_prefix: usize,
    cap: usize,
    probes: usize,
) -> Option<(BitSet, usize, usize)> {
    // Probing the middle only pays off if a long suffix can reuse it.
    // Require room for at least one word's worth of light weights.
    if a.len() < 64 || a[0] > max_prefix / 64 {
        return None;
    }
    let mut dp = BitSet::ones(1);
    let mut m = 0;
    for (i, &x) in a.iter().take(probes).enumerate() {
        if x > max_prefix - m {
            break;
        }
        m += x;
        dp.resize(m + 1);
        dp.shl_bitor_assign(x);
        let cut = i + 1;
        if !cut.is_power_of_two() && a.get(cut).is_none_or(|&v| v <= max_prefix - m) {
            continue;
        }
        let edge = dp.words()[..=m / 128]
            .iter()
            .rposition(|&x| x != !0)
            .map_or(0, |i| 64 * (i + 1));
        if spans(&a[cut..], m, edge, cap, 0) {
            return Some((dp, edge, cut));
        }
    }
    None
}

fn interval(a: &[usize], cap: usize, total: usize) -> Option<BitSet> {
    let (mut dp, edge, cut) = middle(a, cap, cap, 128)?;
    dp.resize(edge);
    for &v in a[cut..].iter().take_while(|&&v| v < edge) {
        dp.shl_bitor_assign(v);
    }
    let mut out = BitSet::ones(cap + 1);
    out.words_mut()[..edge / 64].copy_from_slice(dp.words());
    for j in total - cap..edge {
        out.set(total - j, dp.get(j));
    }
    Some(out)
}

// For each cardinality, the two extreme sums and the common residue
// bound the answer. Return only if the bound can actually be attained.
fn cardinality(a: &[usize], ids: &[usize], limit: usize) -> Option<(usize, Vec<usize>)> {
    let pitch = spacing(ids.iter().map(|&i| a[i])).max(1);
    let (mut lower, mut upper) = (0usize, 0usize);
    let (mut best, mut count, mut slack) = (0, 0, 0);
    for (k, (&i, &j)) in ids.iter().zip(ids.iter().rev()).enumerate() {
        if a[i] > limit - lower {
            break;
        }
        lower += a[i];
        upper = upper.saturating_add(a[j]).min(limit);
        let bound = upper - (upper - lower) % pitch;
        if bound > best {
            best = bound;
            count = k + 1;
            slack = best - lower;
            if best == limit {
                break;
            }
        }
    }
    let mut chosen = ids[..count].to_vec();
    let mut end = ids.len();
    for j in (0..count).rev() {
        if slack == 0 {
            break;
        }
        let x = a[chosen[j]];
        end -= 1;
        while a[ids[end]] - x > slack {
            end -= 1;
        }
        chosen[j] = ids[end];
        slack -= a[chosen[j]] - x;
    }
    if slack != 0 {
        chosen.clear();
        slack = best;
        for &i in ids.iter().rev() {
            if a[i] <= slack {
                chosen.push(i);
                slack -= a[i];
                if slack == 0 {
                    break;
                }
            }
        }
    }
    (slack == 0).then_some((best, chosen))
}

fn residue_sum(
    a: &[usize],
    limit: usize,
    max_count: usize,
    pitch: usize,
    residue: usize,
) -> Option<(usize, Vec<usize>)> {
    let mut ids = Vec::new();
    let mut best = 0;
    let mut goal = 0;
    if residue == 0 {
        let mut exceptions = Vec::new();
        for (i, &x) in a.iter().enumerate() {
            if x <= limit && !x.is_multiple_of(pitch) {
                if exceptions.len() == a.len().ilog2() as usize {
                    return None;
                }
                exceptions.push(i);
            }
        }
        let mut mask = 0;
        'subsets: for bits in 0..1usize << exceptions.len() {
            let mut left = limit;
            for (j, &i) in exceptions.iter().enumerate() {
                if bits >> j & 1 != 0 {
                    if a[i] > left {
                        continue 'subsets;
                    }
                    left -= a[i];
                }
            }
            let value = limit - left % pitch;
            if value > best {
                best = value;
                goal = left - left % pitch;
                mask = bits;
            }
        }
        ids.extend(
            exceptions
                .into_iter()
                .enumerate()
                .filter_map(|(i, j)| (mask >> i & 1 != 0).then_some(j)),
        );
    } else {
        let mut count = 0;
        for k in 1..=max_count.min(256) {
            let r = (residue as u128 * k as u128 % pitch as u128) as usize;
            if r > limit {
                continue;
            }
            let value = limit - (limit - r) % pitch;
            if value > best || value == best && count < 3 {
                best = value;
                count = k;
            }
            if best == limit && count > 2 {
                break;
            }
        }
        if count < 2
            || (best != limit
                && (max_count > 256 || a.iter().any(|&x| x <= limit && x % pitch != residue)))
        {
            return None;
        }
        goal = best;
        for (i, &x) in a.iter().enumerate() {
            if ids.len() == count - 2 {
                break;
            }
            if x > 0 && x <= best / count {
                ids.push(i);
                goal -= x;
            }
        }
    }
    // Keep the search disjoint from the items already used.
    let mut begin = 0;
    let mut gap = 0..0;
    for end in ids.iter().copied().chain([a.len()]) {
        if end - begin > gap.len() {
            gap = begin..end;
        }
        begin = end + 1;
    }
    if residue == 0 && goal != 0 {
        let n = ids.len();
        let mut remaining = goal;
        for i in gap.clone() {
            let x = a[i];
            if x != 0 && x <= remaining && x.is_multiple_of(pitch) {
                ids.push(i);
                remaining -= x;
                if remaining == 0 {
                    return Some((best, ids));
                }
            }
        }
        ids.truncate(n);
    }
    let mut tail = Vec::new();
    if goal != 0 && (gap.is_empty() || !adjust(&a[gap.clone()], limit, goal, &mut tail)) {
        return None;
    }
    ids.extend(tail.into_iter().map(|i| gap.start + i));
    Some((best, ids))
}

// Each slot retains just one index. Check the full delta and skip reused indices.
fn adjust(a: &[usize], limit: usize, goal: usize, chosen: &mut Vec<usize>) -> bool {
    let n = a.len().min(4096);
    let mut slots = vec![usize::MAX; 4 * n.next_power_of_two()];
    let mask = slots.len() - 1;
    let mut delta = Vec::with_capacity(n);
    let mut j = 0;
    for (i, &x) in a[..n].iter().enumerate() {
        let d = if chosen.get(j) == Some(&i) {
            j += 1;
            -(x as isize)
        } else if x <= limit {
            x as isize
        } else {
            0
        };
        delta.push(d);
        if d != 0 {
            slots[d as usize & mask] = i;
        }
    }
    let goal = goal as isize;
    // With about n² pair sums, more offsets pay off on a wider range.
    let trials = (limit / (n * n)).saturating_mul(32).clamp(8, 512).min(n);
    for i in 0..=trials {
        let x = if i == 0 { 0 } else { delta[i - 1] };
        for (j, &y) in delta.iter().enumerate().skip(i) {
            let z = goal - x - y;
            let k = slots[z as usize & mask];
            if k != usize::MAX && k > j && delta[k] == z {
                for v in [i.wrapping_sub(1), j, k] {
                    if v == usize::MAX || delta[v] == 0 {
                        continue;
                    }
                    if delta[v] < 0 {
                        let pos = chosen.iter().position(|&id| id == v).unwrap();
                        chosen.swap_remove(pos);
                    } else {
                        chosen.push(v);
                    }
                }
                return true;
            }
        }
    }
    false
}

// Each half has 2^(n/2) sums. Compare them with the size of a table.
fn prefer_halves(n: usize, cap: usize) -> bool {
    n < usize::BITS as usize && 1usize << (n / 2) <= cap
}

fn expand(mask: usize, ranges: &[Range<usize>], order: &[usize]) -> Vec<usize> {
    let mut ids = Vec::new();
    for (i, range) in ranges.iter().enumerate() {
        if mask >> i & 1 != 0 {
            ids.extend_from_slice(&order[range.clone()]);
        }
    }
    ids
}

#[derive(Debug, Clone)]
struct Halves {
    left: Vec<(usize, usize)>,
    right: Vec<(usize, usize)>,
    cut: usize,
}

impl Halves {
    fn new(weights: &[usize], limit: usize) -> Self {
        let cut = weights.len() / 2;
        Self {
            left: half_sums(&weights[..cut], limit),
            right: half_sums(&weights[cut..], limit),
            cut,
        }
    }

    fn best(&self, limit: usize) -> (usize, usize) {
        let mut j = self.right.len() - 1;
        let mut best = (0, 0);
        for &(x, mask) in &self.left {
            if x > limit {
                break;
            }
            while self.right[j].0 > limit - x {
                j -= 1;
            }
            let sum = x + self.right[j].0;
            if sum > best.0 {
                best = (sum, mask | (self.right[j].1 << self.cut));
                if sum == limit {
                    break;
                }
            }
        }
        best
    }
}

fn half_sums(weights: &[usize], limit: usize) -> Vec<(usize, usize)> {
    let mut a = vec![(0, 0)];
    for (i, &w) in weights.iter().enumerate() {
        let mut b = Vec::with_capacity(2 * a.len());
        let mut k = 0;
        for &(x, m) in &a {
            if x > limit - w {
                break;
            }
            while k < a.len() && a[k].0 < x + w {
                b.push(a[k]);
                k += 1;
            }
            b.push((x + w, m | 1 << i));
        }
        b.extend_from_slice(&a[k..]);
        a = b;
    }
    a
}

fn blocks(mut remaining: usize) -> impl Iterator<Item = usize> {
    let mut block = 1;
    std::iter::from_fn(move || {
        let k = block.min(remaining);
        remaining -= k;
        block = block.saturating_mul(2);
        (k != 0).then_some(k)
    })
}

#[derive(Debug, Clone)]
enum Table {
    Columns(Columns, Vec<u16>),
    Blocks {
        pitch: usize,
        words: Vec<u32>,
        values: Vec<u16>,
    },
    Short(Vec<u16>),
    Wide(Vec<u32>),
}

impl Table {
    fn new(a: &[usize], s: usize, cap: usize, unordered: bool) -> Self {
        if a.len() < u16::MAX as usize {
            // For a short input, a scan costs less than tracking the frontier.
            let mut scan = a.len() <= 128;
            if s <= cap && (a.len() > 128 || !unordered && a.len() >= 64) {
                let lo = a[0].min(a[1]);
                let hi = a[0].max(a[1]);
                // Weights this close share a column even if some value is missing.
                if !unordered && lo >= 32 && a.iter().all(|&x| x >= lo && x - lo <= 3) {
                    return Columns::new(s, (lo + hi) / 2).times(a, false).unwrap();
                }
                if let Some(layout) = Columns::detect(a, s) {
                    scan = false;
                    if unordered {
                        let mut first = vec![0u16; layout.modulus + 1];
                        first[0] = !0;
                        layout
                            .solve(a, usize::MAX, |t, k, d| {
                                record_word(&mut first, k, d, !(t as u16))
                            })
                            .unwrap();
                        return Self::Columns(layout, first);
                    }
                    if (a.len() > 128 || layout.pitch <= s.isqrt())
                        && let Some(times) = layout.times(a, true)
                    {
                        return times;
                    }
                }
            }
            let mut times = vec![0u16; s.min(cap) + 1];
            times[0] = !0;
            let record = |t: u32, k, d| record_word(&mut times, k, d, !(t as u16));
            // On a clipped table only scan short prefixes. Count their
            // words before choosing whether to track the unfilled ones.
            if scan && s > cap {
                let mut end = 0;
                let mut words = 0;
                for &x in a {
                    end = (end + x).min(cap);
                    words += end / 64 + 1;
                }
                scan = words <= 1 << 19;
            }
            if scan {
                dense(a, s.min(cap), record);
            } else if s > cap {
                truncated(a, cap, 1, false, record);
            } else {
                build(a, s, record);
            }
            Self::Short(times)
        } else {
            let mut times = vec![0u32; s.min(cap) + 1];
            times[0] = !0;
            let record = |t: u32, k, d| record_word(&mut times, k, d, !t);
            if s > cap {
                truncated(a, cap, 1, false, record);
            } else {
                build(a, s, record);
            }
            Self::Wide(times)
        }
    }

    fn short_time(times: &[u16], x: usize) -> Option<usize> {
        let t = *times.get(x)?;
        (t != 0).then_some(!t as usize)
    }

    #[inline]
    fn get(&self, x: usize) -> Option<usize> {
        match self {
            Self::Blocks {
                pitch,
                words,
                values,
            } => {
                let mask = pitch - 1;
                let k = (x & mask) | ((x >> 6) & !mask);
                let v = *words.get(k)? as usize;
                let t = if v < 1 << 16 {
                    v as u16
                } else {
                    values[v - (1 << 16) + ((x >> pitch.trailing_zeros()) & 63)]
                };
                (t != 0).then_some(!t as usize)
            }
            Self::Columns(layout, times) => {
                if x > layout.sum {
                    return None;
                }
                Self::short_time(times, layout.pos(x))
            }
            Self::Short(times) => Self::short_time(times, x),
            Self::Wide(times) => {
                let t = *times.get(x)?;
                (t != 0).then_some(!t as usize)
            }
        }
    }
}

fn ones(mut word: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        (word != 0).then(|| {
            let i = word.trailing_zeros() as usize;
            word &= word - 1;
            i
        })
    })
}

fn record_word<T>(times: &mut [T], k: usize, d: u64, t: T)
where
    T: Copy,
{
    let block = &mut times[k * 64..];
    if d == u64::MAX {
        block[..64].fill(t);
    } else {
        ones(d).for_each(|i| block[i] = t);
    }
}

fn total(a: &[usize]) -> usize {
    a.iter()
        .copied()
        .try_fold(0usize, usize::checked_add)
        .unwrap()
}

// Each bit summarizes a word. A non-aligned shift can touch its neighbor.
fn shifted_words(live: &[u64], u: usize, q: usize, r: usize) -> u64 {
    let w = u - q / 64;
    let s = q % 64;
    let mut cand = live[w] << s;
    if r != 0 {
        cand |= cand << 1;
    }
    if w != 0 {
        if s != 0 {
            cand |= live[w - 1] >> (64 - s);
        }
        if r != 0 {
            cand |= live[w - 1] >> (63 - s);
        }
    }
    cand
}

// The live mask marks nonempty words and open marks words with holes.
// Only intersections after shifting can add sums.
// In descending order each nonempty source has weight at least x.
// The summaries may overestimate the live and non-full words. A dense
// block can therefore postpone refreshing them without losing a shift.
fn sweep(a: &[usize], limit: usize) -> BitSet {
    let mut dp = BitSet::new((limit / 64 + 1) * 64);
    let words = dp.words_mut();
    let mut end = words.len();
    words[end - 1] = !(u64::MAX >> (63 - limit % 64));
    let mut open = vec![!0u64; end.div_ceil(64)];
    let mut live = vec![0u64; open.len()];
    for (round, &x) in a.iter().rev().enumerate() {
        let q = x / 64;
        let r = x % 64;
        let lo = x / 32;
        let s = q % 64;
        // Above a third of the limit only singleton sources can fit.
        // Enumerate them while there are fewer than one per sixteen words.
        if x > limit / 3 && a.len() <= limit / 1024 {
            for &y in &a[a.len() - round..] {
                if y > limit - x {
                    break;
                }
                let k = (x + y) / 64;
                words[k] |= 1 << ((x + y) % 64);
                live[k / 64] |= 1 << (k % 64);
            }
        } else if x <= limit / 2 && lo < end {
            let left = lo / 64;
            let right = (end - 1) / 64;
            for u in (left..=right).rev() {
                if open[u] == 0 {
                    continue;
                }
                let mut cand = shifted_words(&live, u, q, r) & open[u];
                if cand == 0 {
                    continue;
                }
                if u == left {
                    cand &= !0 << (lo % 64);
                }
                if u == right {
                    cand &= !0 >> (63 - (end - 1) % 64);
                }
                // Only nonoverlapping blocks can be shifted all at once.
                if q >= 64 {
                    let l = u * 64;
                    let h = 64.min(end - l);
                    let (src, dst) = words.split_at_mut(l);
                    let z = l - q;
                    if r != 0 {
                        let src = &src[z - 1..z + h];
                        for (d, pair) in dst[..h].iter_mut().zip(src.windows(2)) {
                            *d |= pair[1] << r | pair[0] >> (64 - r);
                        }
                    } else {
                        for (d, &p) in dst[..h].iter_mut().zip(&src[z..z + h]) {
                            *d |= p;
                        }
                    }
                    live[u] |= cand;
                    if round % 32 == 0 {
                        let (mut o, mut mask) = (0, 0);
                        for (j, &v) in dst[..h].iter().enumerate() {
                            o |= u64::from(v != !0) << j;
                            mask |= u64::from(v != 0) << j;
                        }
                        open[u] = o;
                        live[u] = mask;
                    }
                } else {
                    while cand != 0 {
                        let b = 63 - cand.leading_zeros() as usize;
                        let k = u * 64 + b;
                        cand ^= 1 << b;
                        let d = difference(words, k, q, r);
                        words[k] |= d;
                        if d != 0 {
                            live[u] |= 1 << b;
                            if words[k] == !0 {
                                open[u] ^= 1 << b;
                            }
                        }
                    }
                }
            }
        }
        words[q] |= 1 << r;
        live[q / 64] |= 1 << s;
        while end > 0 && words[end - 1] == !0 {
            end -= 1;
        }
    }
    words[0] |= 1;
    dp
}

fn truncated(
    a: &[usize],
    limit: usize,
    mut pitch: usize,
    decision: bool,
    mut record: impl FnMut(u32, usize, u64),
) -> (BitSet, Option<Columns>) {
    // The spacing can survive a few exceptions and repeated weights.
    if pitch == 1 {
        let samples = a.as_chunks::<32>().0.iter().take(2);
        for sample in samples.chain(a.last_chunk()) {
            let p = spacing(sample.iter().copied());
            let common =
                || a.iter().filter(|&&x| x % p == sample[0] % p).count() * 4 >= 3 * a.len();
            if (2..=4096).contains(&p)
                && p <= limit / 128
                && (a[0] > limit / 128 && a.len() > 256 || p >= 32 || p > 2 && common())
            {
                pitch = p;
                break;
            }
        }
    }
    // A few light shifts with no reliable period are cheaper on a plain
    // bitset, and so are more of them if each moves at least two words.
    // Without timestamps, no separate change list is needed.
    let mixed = || {
        let head = a.iter().take(16);
        head.filter(|&&x| x % pitch != a[0] % pitch).count() >= 4
    };
    let few = a.len() <= 192 && (pitch == 1 || mixed());
    let coarse = pitch <= 2 && a.len() <= 1024 && a[0] >= 128;
    if decision && a[1] <= limit / 128 && (few || coarse) {
        let mut dp = BitSet::ones(1);
        for &x in a {
            dp.resize((dp.len() + x).min(limit + 1));
            dp.shl_bitor_assign(x);
        }
        return (dp, None);
    }
    if decision && pitch == 1 && a[0] > limit / 128 {
        return (sweep(a, limit), None);
    }
    let layout = Columns::new(limit, pitch);
    let rows = layout.rows;
    let width = rows.div_ceil(64);
    let mut dp = BitSet::new(layout.modulus + 1);
    let bits = dp.words_mut();
    let mut open = vec![!0u64; pitch * width];
    let mut live = vec![0u64; pitch * width];
    let mut start = vec![usize::MAX; pitch];
    let mut end = vec![0; pitch];
    let mut active: Vec<usize> = Vec::new();
    for c in 0..pitch {
        let last = (limit - c) / pitch;
        let k = last / 64;
        bits[c * rows + k] |= !(u64::MAX >> (63 - last % 64));
        end[c] = k + 1;
    }
    let mut changed = Vec::new();
    // Light multiples fill columns quickly. Short, mixed columns benefit
    // more from rejecting heavy pairs above the limit.
    let ascending = a[0] <= limit / 128
        && (pitch < 128
            || limit / pitch > 2048
            || a.iter()
                .take(32)
                .filter(|x| x.is_multiple_of(pitch))
                .count()
                >= 16);
    let mut top = 0usize;
    for index in 0..a.len() {
        let i = if ascending {
            index
        } else {
            a.len() - 1 - index
        };
        let x = a[i];
        top = top.saturating_add(x).min(limit);
        if ascending && i % 128 == 0 && end.iter().all(|&k| k <= x / pitch / 64) {
            break;
        }
        let r = x % pitch;
        // Zero stays out of the frontier. In descending order the previous
        // nonempty subsets all weigh at least x.
        let low = if ascending {
            0
        } else {
            x.saturating_mul(2) / pitch / 64
        };
        for &c in &active {
            let j = c + r;
            let dest = if j >= pitch { j - pitch } else { j };
            let shift = x / pitch + usize::from(j >= pitch);
            let low = low.max(start[c].saturating_add(shift) / 64);
            let hi = end[dest].min(top / pitch / 64 + 1);
            if low >= hi {
                continue;
            }

            let (q, b) = (shift / 64, shift % 64);
            let offset = dest * rows;
            let src = &bits[c * rows..][..rows];
            let occupied = &live[c * width..][..width];
            for u in low / 64..=(hi - 1) / 64 {
                let free = open[dest * width + u];
                if free == 0 {
                    continue;
                }
                let mut candidates = shifted_words(occupied, u, q, b) & free;
                if u == low / 64 {
                    candidates &= u64::MAX << (low % 64);
                }
                if u == (hi - 1) / 64 {
                    candidates &= u64::MAX >> (63 - (hi - 1) % 64);
                }
                for i in ones(candidates) {
                    let k = u * 64 + i;
                    let z = k - q;
                    let mut d = src[z] << b;
                    if b != 0 && z != 0 {
                        d |= src[z - 1] >> (64 - b);
                    }
                    d &= !bits[offset + k];
                    if d != 0 {
                        changed.push((dest, k, d));
                    }
                }
            }
        }
        let t = i as u32 + 1;
        // Commit the entire shift together so no item is used twice.
        let z = x / pitch;
        let k = z / 64;
        let d = 1u64 << (z % 64);
        if bits[r * rows + k] & d == 0 {
            changed.push((r, k, d));
        }
        for (c, k, d) in changed.drain(..) {
            let z = c * rows + k;
            if start[c] == usize::MAX {
                active.push(c);
            }
            start[c] = start[c].min(k * 64);
            live[c * width + k / 64] |= 1 << (k % 64);
            bits[z] |= d;
            if bits[z] == !0 {
                open[c * width + k / 64] &= !(1 << (k % 64));
                while end[c] > 0 && bits[c * rows + end[c] - 1] == !0 {
                    end[c] -= 1;
                }
            }
            if pitch == 1 {
                record(t, k, d)
            } else {
                for i in ones(d) {
                    let id = (k * 64 + i) * pitch + c;
                    record(t, id / 64, 1 << (id % 64));
                }
            }
        }
    }
    bits[0] |= 1;
    (dp, (pitch > 1).then_some(layout))
}

fn dense(a: &[usize], sum: usize, mut record: impl FnMut(u32, usize, u64)) {
    let mut bits = vec![0u64; sum / 64 + 1];
    bits[0] = 1;
    // Mark padding as already reached so a clipped scan never records it.
    bits[sum / 64] |= !(u64::MAX >> (63 - sum % 64));
    let mut top = 0usize;
    for (i, &x) in a.iter().enumerate() {
        if x == 0 {
            continue;
        }
        top = (top + x).min(sum);
        let q = x / 64;
        let r = x % 64;
        for k in (q..=top / 64).rev() {
            let d = difference(&bits, k, q, r);
            if d != 0 {
                bits[k] |= d;
                record(i as u32 + 1, k, d);
            }
        }
    }
}

#[inline(always)]
fn difference(bits: &[u64], k: usize, q: usize, r: usize) -> u64 {
    let j = k - q;
    let mut src = bits[j] << r;
    if j != 0 && r != 0 {
        src |= bits[j - 1] >> (64 - r);
    }
    src & !bits[k]
}

// Queue each changed word once. Its whole difference propagates together.
#[inline(always)]
fn visit(
    bits: &[u64],
    tmp: &mut [u64],
    next: &mut Vec<usize>,
    k: usize,
    q: usize,
    r: usize,
    top: usize,
) {
    if k >= q && k <= top && tmp[k] == 0 && bits[k] != u64::MAX {
        let d = difference(bits, k, q, r);
        if d != 0 {
            tmp[k] = d;
            next.push(k);
        }
    }
}

// With previous shift h and new shift b, a new sum x either continues a
// difference at x-h, follows an old difference there, or starts at b plus
// a left endpoint. Complement symmetry reflects the latter from the old
// right endpoints. Only commit the queued words after all reads of the old set.
fn build(a: &[usize], s: usize, mut record: impl FnMut(u32, usize, u64)) -> BitSet {
    let mut dp = BitSet::new(s + 1);
    let bits = dp.words_mut();
    let mut tmp = vec![0u64; bits.len()];
    let mut open = Vec::new();
    let mut known = 0;
    bits[0] = 1;
    let mut prev = vec![0usize];
    let mut next = Vec::new();
    let (mut m, mut h) = (0usize, 0usize);
    for (idx, &b) in a.iter().enumerate() {
        if b == 0 {
            continue;
        }
        let end = m + b;
        let top = end / 64;
        let (q, r) = (b / 64, b % 64);
        let pending = open.len() + (m / 64 + 1 - known);
        next.clear();
        if m == 0 {
            tmp[q] = 1u64 << r;
            next.push(q);
        } else if pending.div_ceil(4) <= prev.len() {
            open.extend(known..top + 1);
            known = top + 1;
            open.retain(|&k| {
                let d = if k < q { 0 } else { difference(bits, k, q, r) };
                if d != 0 {
                    tmp[k] = d;
                    next.push(k);
                }
                (bits[k] | d) != u64::MAX
            });
        } else {
            let (u, v) = (h / 64, h % 64);
            for &k in &prev {
                let j = top - k;
                visit(bits, &mut tmp, &mut next, j, q, r, top);
                if j > q && end % 64 != 63 {
                    visit(bits, &mut tmp, &mut next, j - 1, q, r, top);
                }
                let j = k + u;
                visit(bits, &mut tmp, &mut next, j, q, r, top);
                if v != 0 {
                    visit(bits, &mut tmp, &mut next, j + 1, q, r, top);
                }
            }
            let mut i = 0;
            while i < next.len() {
                let k = next[i];
                i += 1;
                let j = k + u;
                if u != 0 {
                    visit(bits, &mut tmp, &mut next, j, q, r, top);
                }
                if v != 0 {
                    visit(bits, &mut tmp, &mut next, j + 1, q, r, top);
                }
            }
        }

        for &k in &next {
            let d = take(&mut tmp[k]);
            bits[k] |= d;
            record(idx as u32 + 1, k, d);
        }
        swap(&mut prev, &mut next);
        m = end;
        h = b;
    }
    dp
}

// Transposition multiplies indices by 64 * rows modulo pitch * 64 * rows - 1.
// Padding beyond the last quotient lets shifts wrap without aliasing valid sums.
#[derive(Debug, Clone)]
struct Columns {
    sum: usize,
    pitch: usize,
    rows: usize,
    modulus: usize,
}

impl Columns {
    fn detect(a: &[usize], s: usize) -> Option<Self> {
        // A change of stride can hide a period in a single sample. Try
        // both ends and the middle before testing each period on all weights.
        let span = (a.len() / 8).clamp(16, 128);
        for start in [0, (a.len() - span) / 2, a.len() - span] {
            let sub = &a[start..start + span];
            let mut gcds = [0usize; 128];
            let common = spacing(sub.iter().copied());
            for (j, xy) in sub.windows(2).enumerate() {
                gcds[j] = gcd(xy[0] as u64, xy[1] as u64) as usize;
            }
            let mut mode = 0;
            let mut best = span / 8;
            let mut streak = 0;
            let mut last = 0;
            gcds[..span - 1].sort_unstable();
            for &v in &gcds[..span - 1] {
                if last != v {
                    streak = 0;
                    last = v;
                }
                streak += 1;
                if v >= 32 && streak > best {
                    mode = v;
                    best = streak;
                }
            }
            let inside = &sub[span / 4..span - span / 4];
            for p in [divisor(inside.iter().copied()), mode, common] {
                // Keep at least two words per column so padding stays bounded.
                if p < 32 || p > s / 128 {
                    continue;
                }
                let mut mass = 0;
                let mut missed = 0;
                for &x in a {
                    if x % p == 0 {
                        mass += x;
                    } else {
                        missed += 1;
                    }
                }
                if (missed >= 8 || a.len() <= 128)
                    && (mass >= s / 4
                        || missed <= a.len() / 2
                        || (p >= 64 && a.iter().all(|&x| (x % p) <= 1)))
                {
                    return Some(Self::new(s, p));
                }
            }
        }
        None
    }

    fn new(s: usize, pitch: usize) -> Self {
        let rows = (s / pitch + 2).div_ceil(64);
        Self {
            sum: s,
            pitch,
            rows,
            modulus: pitch * rows * 64 - 1,
        }
    }

    fn pos(&self, x: usize) -> usize {
        x % self.pitch * (self.rows * 64) + x / self.pitch
    }

    #[inline(always)]
    fn sub(&self, x: usize, y: usize) -> usize {
        if x >= y { x - y } else { x + self.modulus - y }
    }

    #[inline(always)]
    fn add(&self, x: usize, y: usize) -> usize {
        let z = x + y;
        if z >= self.modulus {
            z - self.modulus
        } else {
            z
        }
    }

    #[inline(always)]
    fn visit(&self, bits: &[u64], tmp: &mut [u64], next: &mut Vec<usize>, k: usize, shift: usize) {
        if tmp[k] != 0 || bits[k] == u64::MAX {
            return;
        }
        let j = self.sub(k * 64, shift);
        let (w, r) = (j / 64, j % 64);
        let mut d = bits[w] >> r;
        if r != 0 {
            d |= bits[w + 1] << (64 - r);
        }
        d &= !bits[k];
        if d != 0 {
            tmp[k] = d;
            next.push(k);
        }
    }

    #[inline(always)]
    fn pair(&self, bits: &[u64], tmp: &mut [u64], next: &mut Vec<usize>, x: usize, shift: usize) {
        let k = x / 64;
        self.visit(bits, tmp, next, k, shift);
        if !x.is_multiple_of(64) {
            let k = if k + 1 == tmp.len() { 0 } else { k + 1 };
            self.visit(bits, tmp, next, k, shift);
        }
    }

    fn times(&self, a: &[usize], dense: bool) -> Option<Table> {
        let p = self.pitch;
        let rows = self.rows;
        let base = |k: usize| k % rows * 64 * p + k / rows;
        let scatter = |times: &mut [u16], offset: usize, d: u64, t: u16| {
            ones(d).for_each(|i| times[offset + p * i] = t);
        };
        if !dense || u32::try_from(self.modulus).is_err() {
            let mut times = vec![0; self.sum + 1];
            times[0] = !0;
            self.solve(a, usize::MAX, |t, k, d| {
                scatter(&mut times, base(k), d, !(t as u16))
            })?;
            return Some(Table::Short(times));
        }
        // Probe after a fraction of a pass to catch early mixing. Recheck
        // at one pass if the first shifts were unrepresentative.
        let budget = rows * p / 16;
        // A full word repeats its timestamp across 64 rows. Copy these rows
        // in sum order, then fill the partial words at their original positions.
        let mut full = vec![0u16; rows * p];
        // Short columns fill after few shifts, so the list of partial
        // words can cost more than writing the timestamps directly.
        let limit = full.len() * rows.min(6);
        let mut partial: Vec<(u32, u64, u16)> = Vec::with_capacity(limit);
        // Bound the space for scattered writes. Frequent partial words
        // erase the benefit of copying whole rows.
        let mut direct: Vec<u16> = Vec::new();
        self.solve(a, budget, |t, k, d| {
            if !direct.is_empty() {
                scatter(&mut direct, base(k), d, !(t as u16));
            } else if d == u64::MAX {
                full[k] = !(t as u16);
            } else {
                partial.push((base(k) as u32, d, !(t as u16)));
                if partial.len() == limit {
                    direct = vec![0; self.sum + 1];
                    for (idx, &t) in full.iter().enumerate() {
                        if t != 0 {
                            scatter(&mut direct, base(idx), !0, t);
                        }
                    }
                    for &(k, d, t) in &partial {
                        scatter(&mut direct, k as usize, d, t);
                    }
                }
            }
        })?;
        if !direct.is_empty() {
            direct[0] = !0;
            return Some(Table::Short(direct));
        }
        // With power-of-two strides, indexing a 64-row block needs only
        // shifts and masks. Keep a single time per block when few need
        // explicit values. Offsets start above the range of u16 times.
        if p.is_power_of_two() && partial.len() <= full.len() / 64 {
            let mut words = vec![0u32; full.len()];
            for (i, col) in full.chunks_exact(rows).enumerate() {
                for (j, &t) in col.iter().enumerate() {
                    words[j * p + i] = t as u32;
                }
            }
            let mut values = Vec::new();
            for (offset, d, t) in partial.into_iter().chain([(0, 1, !0)]) {
                let x = offset as usize;
                let k = (x & (p - 1)) | ((x >> 6) & !(p - 1));
                if words[k] == 0 {
                    words[k] = (1 << 16) + values.len() as u32;
                    values.resize(values.len() + 64, 0u16);
                }
                record_word(&mut values, (words[k] as usize - (1 << 16)) / 64, d, t);
            }
            return Some(Table::Blocks {
                pitch: p,
                words,
                values,
            });
        }
        let mut times = Vec::with_capacity(full.len() * 64);
        let mut row = vec![0u16; p];
        for i in 0..rows {
            for (x, col) in row.iter_mut().zip(full.chunks_exact(rows)) {
                *x = col[i];
            }
            for _ in 0..64 {
                times.extend_from_slice(&row);
            }
        }
        for (offset, d, t) in partial {
            scatter(&mut times, offset as usize, d, t);
        }
        times[0] = !0;
        Some(Table::Short(times))
    }

    fn prefer_flat(&self, a: &[usize], processed: usize, added: usize, early: bool) -> bool {
        let p = self.pitch;
        let words = self.rows * p;
        let mass = total(&a[..processed]);
        // Different multiples of the stride keep columns compact unless
        // the outliers mix residues and the prefix fills quickly. A single
        // outlying residue only moves whole columns.
        if a.iter().any(|&x| x > p && x % p == 0) {
            let outliers = a.iter().copied().filter(|x| x % p > 4);
            let mut residues = outliers.clone().map(|x| x % p);
            let first = residues.next();
            return divisor(outliers) == 1
                && residues.any(|r| Some(r) != first)
                && added < self.sum * 3 / 4
                && (added * 4 >= mass * 3 || early && processed * 4 <= a.len());
        }
        // With a single repeated stride, wait for a full pass worth of
        // changes. Avoid restarting late or when many bits change together.
        if early || added >= 10 * words || (processed * 3 > a.len() && added * 4 < mass * 3) {
            return false;
        }
        if added * 8 < mass && a.iter().filter(|&&x| x.abs_diff(p) > p / 8).count() <= a.len() / 8 {
            return false;
        }
        // A handful of distinct shifts can still keep the residues sparse.
        // Lower the cutoff if words are fragmented or sums are already dense.
        let cutoff = if added < 2 * words || added * 2 >= mass {
            3
        } else {
            p.ilog2() as usize + 1
        };
        let mut values = [0; usize::BITS as usize];
        let mut n = 0;
        for &x in a {
            if !values[..n].contains(&x) {
                if n == cutoff {
                    return true;
                }
                values[n] = x;
                n += 1;
            }
        }
        false
    }

    fn solve(
        &self,
        a: &[usize],
        mut budget: usize,
        mut record: impl FnMut(u32, usize, u64),
    ) -> Option<BitSet> {
        let l = self.rows * self.pitch;
        let mut dp = BitSet::new((l + 1) * 64);
        let bits = dp.words_mut();
        let mut tmp = vec![0u64; l];
        bits[0] = 1;
        bits[l - 1] |= 1 << 63;
        let mut prev = vec![0usize];
        let mut next = Vec::new();
        let (mut m, mut h) = (0usize, 0usize);
        let mut early = true;
        let mut added = 0;
        for (i, &b) in a.iter().enumerate() {
            if b == 0 {
                continue;
            }
            let shift = self.pos(b);
            let end = self.add(m, shift);
            let rev = self.sub(end, 63);
            next.clear();
            if m == 0 {
                tmp[shift / 64] = 1u64 << (shift % 64);
                next.push(shift / 64);
            } else if prev.len().saturating_mul(8) >= l {
                for k in 0..l {
                    self.visit(bits, &mut tmp, &mut next, k, shift);
                }
            } else {
                for &k in &prev {
                    self.pair(bits, &mut tmp, &mut next, self.sub(rev, k * 64), shift);
                    self.pair(bits, &mut tmp, &mut next, self.add(k * 64, h), shift);
                }
                let mut j = 0;
                while j < next.len() {
                    let k = next[j];
                    j += 1;
                    self.pair(bits, &mut tmp, &mut next, self.add(k * 64, h), shift);
                }
            }

            if budget != usize::MAX {
                added += next
                    .iter()
                    .map(|&k| tmp[k].count_ones() as usize)
                    .sum::<usize>();
                if budget <= next.len() {
                    if self.prefer_flat(a, i + 1, added, early) {
                        return None;
                    }
                    budget = if early { l - l / 16 } else { usize::MAX };
                    early = false;
                } else {
                    budget -= next.len();
                }
            }
            for &k in &next {
                let d = take(&mut tmp[k]);
                bits[k] |= d;
                record(i as u32 + 1, k, d);
            }
            bits[l] = bits[0] >> 1;
            swap(&mut next, &mut prev);
            m = end;
            h = shift;
        }
        Some(dp)
    }
}

// A full middle leaves only the reflected holes at the top to fill.
// The holes at the bottom stay unchanged for shifts at least this wide.
fn extend_prefix<T>(
    first: &mut Vec<T>,
    a: &[usize],
    k: usize,
    holes: u64,
    never: T,
    time: impl Fn(usize) -> T,
) where
    T: Copy,
{
    for (i, &x) in a.iter().enumerate().skip(k) {
        let t = time(i + 1);
        let last = first.len() - 1;
        ones(holes).for_each(|j| first[last - j] = t);
        first.resize(first.len() + x, t);
    }
    let last = first.len() - 1;
    ones(holes).for_each(|j| first[last - j] = never);
}

fn prefix<T>(a: &[usize], s: usize, never: T, time: impl Fn(usize) -> T) -> Option<Vec<T>>
where
    T: Copy + Ord,
{
    if let Some(v) = band(a, s, never, &time) {
        return Some(v);
    }
    if a.len() >= 8 {
        if a.iter().all(|&x| x == a[0]) {
            let mut first = vec![never; s + 1];
            for (i, t) in first.iter_mut().step_by(a[0].max(1)).enumerate() {
                *t = time(i);
            }
            return Some(first);
        }
        let (k, m, holes) = fringe(a);
        let l = 64 - holes.leading_zeros() as usize;
        if spans(&a[k..], m, l, s, l) {
            let mut first = Vec::with_capacity(s + 1);
            first.resize(m + 1, never);
            first[0] = time(0);
            dense(&a[..k], m, |t, k, d| {
                record_word(&mut first, k, d, time(t as usize))
            });
            extend_prefix(&mut first, a, k, holes, never, time);
            return Some(first);
        }
        if let Some((u, v)) = two_weights(a, s) {
            let mut first = vec![never; s + 1];
            let (mut p, mut q) = (vec![time(0)], vec![time(0)]);
            for (k, &w) in a.iter().enumerate() {
                if w == u {
                    p.push(time(k + 1));
                } else if w == v {
                    q.push(time(k + 1));
                }
            }
            // In each residue class mod v, the optimal number of u's never
            // decreases. Exchange u copies of v for v copies of u when earlier.
            let mut row = vec![(0usize, 0i64); v];
            for i in 0..v {
                let x = i as u128 * u as u128;
                row[(x % v as u128) as usize] = (i, -((x / v as u128) as i64));
            }
            for chunk in first.chunks_mut(v) {
                for (t, (i, j)) in chunk.iter_mut().zip(&mut row) {
                    let mut y = q.get(*j as usize).copied().unwrap_or(never);
                    if *j >= u as i64 && *i + v < p.len() && p[*i + v] > y {
                        *j -= u as i64;
                        *i += v;
                        y = q.get(*j as usize).copied().unwrap_or(never);
                    }
                    *t = p.get(*i).copied().unwrap_or(never).min(y);
                    *j += 1;
                }
            }
            let mut top = (p.len() - 1) * u + (q.len() - 1) * v;
            for (k, &w) in a.iter().enumerate() {
                if w == u || w == v || w == 0 {
                    continue;
                }
                let t = time(k + 1);
                for z in (0..=top).rev() {
                    first[z + w] = first[z + w].max(first[z].min(t));
                }
                top += w;
            }
            return Some(first);
        }
    }
    // Light leading weights can fill an interval that later weights extend.
    if a.len() > 256 {
        let end = total(&a[..256]);
        if end <= 65536 {
            let mut times = Vec::with_capacity(s + 1);
            times.resize(end + 1, never);
            times[0] = time(0);
            dense(&a[..256], end, |t, k, d| {
                record_word(&mut times, k, d, time(t as usize))
            });
            if !times.contains(&never) && spans(&a[256..], end, 0, s, 0) {
                extend_prefix(&mut times, a, 256, 0, never, time);
                return Some(times);
            }
        }
    }
    None
}

// Once all weights in [u,v] occur, sums of k items form an interval.
// For each cut j, the excess above j*k is bounded by the sum of positive
// excesses over j, and similarly for deficits. Invert those bounds over time.
fn band<T>(a: &[usize], s: usize, never: T, time: impl Fn(usize) -> T) -> Option<Vec<T>>
where
    T: Copy + Ord,
{
    if a.len() < 64 {
        return None;
    }
    let mut u = usize::MAX;
    let mut v = 0;
    for &x in a {
        if x == 0 {
            continue;
        }
        u = u.min(x);
        v = v.max(x);
        if u < 16 || v - u > 12 {
            return None;
        }
    }
    if v == 0 || v == u {
        return None;
    }
    // Bound the total length of the inverse tables by the weight sum.
    if a.len().saturating_mul((v - u) * (v - u + 1)) > s {
        return None;
    }
    let mut seen = 0usize;
    let mut burn = 0;
    for (i, &x) in a.iter().enumerate() {
        if x > 0 {
            seen |= 1 << (x - u);
        }
        if seen.count_ones() as usize == v - u + 1 {
            burn = i + 1;
            break;
        }
    }
    if burn == 0 {
        return None;
    }
    let mut times = vec![time(0)];
    for (i, &x) in a.iter().enumerate() {
        if x > 0 {
            times.push(time(i + 1));
        }
    }
    let mut more = vec![];
    let mut less = vec![];
    for j in u..v {
        let mut p = vec![time(0)];
        let mut q = vec![time(0)];
        for (i, &x) in a.iter().enumerate() {
            if x == 0 {
                continue;
            }
            if x > j {
                p.resize(p.len() + x - j, time(i + 1));
            } else {
                q.resize(q.len() + j + 1 - x, time(i + 1));
            }
        }
        more.push((j, p));
        less.push((j + 1, q));
    }
    let mut first = Vec::with_capacity(s + 1);
    for k in 0..times.len() {
        let start = first.len();
        // Compare the time the k-item upper endpoint reaches x to the time
        // the (k+1)-item lower endpoint falls to x.
        let prefer = |x: usize| {
            let mut hi = time(0);
            for (j, t) in &more {
                hi = hi.min(t.get(x.saturating_sub(j * k)).copied().unwrap_or(never));
            }
            let mut lo = if x < (k + 1) * u {
                never
            } else {
                times.get(k + 1).copied().unwrap_or(never)
            };
            for (j, t) in &less {
                lo = lo.min(
                    t.get((j * (k + 1)).saturating_sub(x))
                        .copied()
                        .unwrap_or(never),
                );
            }
            hi >= lo
        };
        // Exponential search charges the comparisons to the covered interval.
        let cap = (k * v + 1).min(s + 1);
        let mut l = start;
        let mut step = 16;
        while l + step < cap && prefer(l + step) {
            l += step + 1;
            step *= 2;
        }
        let mut r = (l + step).min(cap);
        while l < r {
            let x = (l + r) / 2;
            if prefer(x) {
                l = x + 1;
            } else {
                r = x;
            }
        }
        let stop = l;
        first.resize(stop, time(burn).min(times[k]));
        let w = start.max(k * u).min(stop);
        first[start..w].fill(never);
        for (j, t) in &more {
            let c = j * k;
            let lo = w.max(c + 1).min(stop);
            let hi = (c + t.len()).clamp(lo, stop);
            first[hi..stop].fill(never);
            if lo < hi {
                for (dst, &src) in first[lo..hi].iter_mut().zip(&t[lo - c..hi - c]) {
                    *dst = (*dst).min(src);
                }
            }
        }
        for (j, t) in &less {
            let c = j * k;
            let hi = stop.min(c).max(w);
            let lo = (c + 1).saturating_sub(t.len()).clamp(w, hi);
            first[w..lo].fill(never);
            if lo < hi {
                for (dst, &src) in first[lo..hi]
                    .iter_mut()
                    .zip(t[c + 1 - hi..c + 1 - lo].iter().rev())
                {
                    *dst = (*dst).min(src);
                }
            }
        }
    }
    let prefix = &a[..burn - 1];
    build(prefix, total(prefix), |t, k, d| {
        for i in ones(d) {
            let v = &mut first[k * 64 + i];
            *v = (*v).max(time(t as usize));
        }
    });
    first[0] = time(0);
    Some(first)
}

fn two_weights(a: &[usize], s: usize) -> Option<(usize, usize)> {
    if a.len() < 64 {
        return None;
    }
    let mut sample = [0usize; 16];
    let mut weights = a.iter().copied().filter(|&x| x != 0);
    for x in &mut sample {
        *x = weights.next()?;
    }
    let x = *sample
        .iter()
        .max_by_key(|&&z| sample.iter().filter(|&&w| w == z).count())?;
    let y = *sample
        .iter()
        .filter(|&&z| z != x)
        .max_by_key(|&&z| sample.iter().filter(|&&w| w == z).count())
        .or_else(|| a.iter().find(|&&z| z != 0 && z != x))?;
    let (u, v) = (x.max(y), x.min(y));
    if v > s / 64
        || gcd(u as u64, v as u64) != 1
        || a.iter()
            .filter(|&&t| t != 0 && t != u && t != v)
            .nth(6)
            .is_some()
    {
        return None;
    }
    Some((u, v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rand,
        tools::{
            Xorshift,
            testutil::{exhaustive_sequences, sequence_cases},
        },
    };

    fn naive(a: &[usize], limit: usize) -> BitSet {
        let mut dp = BitSet::ones(1);
        dp.resize(limit + 1);
        a.iter().for_each(|&x| dp.shl_bitor_assign(x));
        dp
    }

    /// The total of each subset, without overflow.
    fn subset_sums(a: &[usize]) -> Vec<u128> {
        let mut sums = vec![0];
        for &x in a {
            sums.extend_from_within(..);
            let n = sums.len() / 2;
            sums[n..].iter_mut().for_each(|s| *s += x as u128);
        }
        sums
    }

    fn assert_sum(a: &[usize], mut ids: Vec<usize>, sum: usize) {
        ids.sort_unstable();
        assert!(ids.windows(2).all(|p| p[0] != p[1]));
        assert_eq!(sum, ids.iter().map(|&i| a[i]).sum());
    }

    /// Small weights and weights near the multiples of a stride.
    /// The stride and the few weights off it decide which method applies.
    fn for_each_case(max_sum: usize, mut check: impl FnMut(&[usize])) {
        exhaustive_sequences(0..=3usize, 0..=5).for_each(|a| check(&a));
        let mut rng = Xorshift::default();
        for step in [1, 2, 7, 32, 63, 64, 65, 100, 128, 129, 500] {
            let sequences: Vec<_> = sequence_cases(&mut rng, 0..=63usize, 6..=300).collect();
            for mut a in sequences {
                let n = a.len();
                let rows = max_sum / (n * step);
                if rows == 0 {
                    continue;
                }
                rand!(rng, rows: 1..=rows, shift: 0..=step, shape: 0..32usize);
                let width = [1, 2, 4, 13][shape % 4];
                let shift = if shape & 4 == 0 { shift } else { 0 };
                for x in &mut a {
                    *x = *x / width % rows * step + *x % width + shift;
                }
                if rng.gen_bool(0.25) {
                    let start = rng.random(0..=n / 2);
                    a[start..][..n / 2].iter_mut().for_each(|x| *x %= step);
                }
                let (others, max) = [(0, 0), (9, 0), (9, 40), (n / 2, 2)][shape / 8];
                let others = rng.random(0..=others.min(n / 2));
                for (i, x) in rng.random_iter((0..n, 0..=max * step)).take(others) {
                    a[i] = x;
                }
                check(&a);
            }
        }
    }

    /// Distinct weights with a common stride, which a few light weights break.
    fn distinct_weights(n: usize) -> impl Iterator<Item = Vec<usize>> {
        [(3, 1, 4096), (3, 32, 0), (1, 64, 0), (3, 77, 1)]
            .into_iter()
            .flat_map(move |(start, step, shift)| {
                let a: Vec<_> = (start..start + n).map(|i| i * step + shift).collect();
                [vec![], vec![1, step - 1], (1..=9).collect()]
                    .map(|light| [&a[..], &light].concat())
            })
    }

    #[test]
    fn test_subset_sum_problem() {
        let mut rng = Xorshift::default();
        let mut check = |a: &[usize], limit: usize, batch: bool| {
            let sum: usize = a.iter().sum();
            let mut sums = SubsetSumProblem::new(limit);
            if batch {
                sums.extend(a.iter().copied());
            } else {
                a.iter().for_each(|&x| sums.insert(x));
            }
            let end = sum.min(limit);
            let dp = naive(a, end);
            let step = sum / 2048 + 1;
            for j in (rng.random(0..step)..=sum)
                .step_by(step)
                .chain(0..=end.min(64))
                .chain(end.saturating_sub(64)..=end + 1)
                .chain([sum, sum + 1])
            {
                assert_eq!(sums.contains(j), j <= end && dp.get(j));
            }
        };
        let mut rng = Xorshift::default();
        for_each_case(40_000, |a| {
            let sum: usize = a.iter().sum();
            for limit in [usize::MAX, rng.random(0..=sum), rng.random(0..=sum / 4)] {
                check(a, limit, rng.gen_bool(0.5));
            }
        });
        for a in distinct_weights(260) {
            let sum: usize = a.iter().sum();
            for limit in [usize::MAX, sum / 2, sum / 8] {
                check(&a, limit, true);
            }
        }
        for limit in [63, 64, 1000, 4095, 4096, 30000, 65536, 600_000] {
            for low in [1, limit / 9, limit / 6, limit / 3, limit / 2 + 1] {
                let half = limit / 2;
                // The pair fills the limit exactly.
                for (n, pair) in [(33, vec![]), (70, vec![half, limit - half]), (400, vec![])] {
                    rand!(rng, a: [low..=limit; n]);
                    check(&[a, pair].concat(), limit, true);
                }
            }
        }
        // The lightest weights only add up to the limit, with holes just below it.
        let mut a: Vec<_> = (10..=20).chain([40, 48]).collect();
        a.resize(1440, 81);
        let limit = a.iter().sum();
        a.resize(8193, 82);
        check(&a, limit - 1, false);
        check(&a, limit, false);
        // The common factor shrinks the table.
        let mut sums = SubsetSumProblem::new(usize::MAX);
        sums.extend([1 << 62, 1 << 63, 1 << 63]);
        assert!(sums.contains(3 << 62));
        assert!(!sums.contains(1 << 61));
    }

    #[test]
    fn test_incremental() {
        let mut rng = Xorshift::default();
        for limit in [0, 1, 63, 64, 65, 127, 128, 129, 511, 512, 513, 5000] {
            for _ in 0..64 {
                let mut sums = SubsetSumProblem::new(limit);
                let mut a = vec![];
                for _ in 0..3 {
                    rand!(rng, start: 0..=9usize, step: 1..=70usize, n: 1..=300usize, c: 0..=5usize);
                    let step = [1, step][rng.random(0..2usize)];
                    let batch = (0..n / step).map(|i| start + i * step);
                    match rng.random(0..3usize) {
                        0 => sums.extend(batch.clone()),
                        1 => batch.clone().for_each(|x| sums.insert(x)),
                        _ => sums.extend_limitation(batch.clone().map(|x| (x, 1))),
                    }
                    a.extend(batch);
                    sums.insert_limitation(step, c);
                    a.extend(std::iter::repeat_n(step, c));
                    let dp = naive(&a, limit);
                    assert!((0..=limit).all(|j| sums.contains(j) == dp.get(j)));
                    assert!(!sums.contains(limit + 1));
                }
                rand!(rng, x: 1..=130usize);
                sums.insert_limitation(x, usize::MAX);
                a.extend(std::iter::repeat_n(x, limit / x));
                let dp = naive(&a, limit);
                assert!((0..=limit).all(|j| sums.contains(j) == dp.get(j)));
            }
        }
        for_each_case(20000, |a| {
            let sum: usize = a.iter().sum();
            let limit = [usize::MAX, rng.random(0..=sum)][rng.random(0..2usize)];
            let mut sums = SubsetSumProblem::new(limit);
            let mut end = 0;
            while end < a.len() {
                let start = end;
                end = rng.random(start + 1..=a.len());
                sums.extend(a[start..end].iter().copied());
                let dp = naive(&a[..end], sum.min(limit));
                for j in (rng.random(0..7usize)..=sum + 1).step_by(7) {
                    assert_eq!(sums.contains(j), j < dp.len() && dp.get(j));
                }
            }
        });
    }

    #[test]
    fn test_prefix_subset_sum() {
        let check = |a: &[usize]| {
            let table = PrefixSubsetSum::new(a);
            let sum: usize = a.iter().sum();
            let mut expected = vec![None; sum + 2];
            expected[0] = Some(0);
            let mut dp = naive(&[], sum);
            for (i, &x) in a.iter().enumerate() {
                let mut added = dp.clone();
                dp.shl_bitor_assign(x);
                added ^= &dp;
                for j in added.iter_ones() {
                    expected[j] = Some(i + 1);
                }
            }
            assert_eq!(table.shortest_prefix(usize::MAX), None);
            for (j, t) in expected.into_iter().enumerate() {
                assert_eq!(table.shortest_prefix(j), t);
                if j % (sum / 64 + 1) != 0 && j < sum {
                    continue;
                }
                assert_eq!(table.contains(j), t.is_some());
                let ids = table.restore(j);
                assert_eq!(ids.is_some(), t.is_some());
                if let Some(ids) = ids {
                    assert_eq!(Some(ids.last().map_or(0, |&i| i + 1)), t);
                    assert!(ids.is_sorted());
                    assert_sum(a, ids, j);
                }
            }
        };
        for_each_case(50_000, check);
        // Each weight either extends the range of consecutive sums or leaves a gap.
        let mut rng = Xorshift::default();
        for n in 8..=16 {
            for _ in 0..128 {
                let mut a = vec![];
                let mut sum = 0;
                for _ in 0..n {
                    let max = [3, 70][rng.random(0..2usize)];
                    let x = rng.random(0..=max.min(sum + 2));
                    a.push(x);
                    sum += x;
                }
                check(&a);
            }
        }
        // Weights this close share a column.
        for _ in 0..64 {
            rand!(rng, n: 64..=300usize, min: 32..=128usize, width: 1..=3usize);
            rand!(rng, a: [min..=min + width; n]);
            check(&a);
        }
        // Doubling multiples of a stride fill whole words at once. The last
        // weight leaves one partial word at the end of each column in use.
        for step in [32, 64, 65] {
            for light in [3, 31] {
                let mut a: Vec<_> = (0..10).map(|i| step << i).collect();
                a.resize(100, 0);
                a.resize(100 + light, 1);
                check(&a);
                a.push(1000 * step);
                check(&a);
            }
        }
        // Times take 32 bits from this length on.
        for n in [65534, 65535] {
            for w in [1, 40] {
                let mut a = vec![0; n];
                a[n - 40..].fill(w);
                a[n - 1] = 67;
                check(&a);
            }
        }
    }

    #[test]
    fn test_unordered_subset_sum() {
        let check = |a: &[usize]| {
            let table = UnorderedSubsetSum::new(a);
            let sum: usize = a.iter().sum();
            let dp = naive(a, sum + 1);
            for j in 0..=sum + 1 {
                assert_eq!(table.contains(j), dp.get(j));
                if j % (sum / 256 + 1) != 0 && j < sum {
                    continue;
                }
                let ids = table.restore(j);
                assert_eq!(ids.is_some(), dp.get(j));
                if let Some(ids) = ids {
                    assert_sum(a, ids, j);
                }
            }
        };
        for_each_case(60_000, check);
        distinct_weights(130).for_each(|a| check(&a));
        // Totals beyond any table.
        let mut rng = Xorshift::default();
        for n in 1..=10 {
            for bits in [28, 40, 60] {
                rand!(rng, a: [0..=1usize << bits; n]);
                let table = UnorderedSubsetSum::new(&a);
                let mut sums = subset_sums(&a);
                sums.sort_unstable();
                for x in sums.iter().flat_map(|&s| [s, s + 1]) {
                    let reachable = sums.binary_search(&x).is_ok();
                    let x = x as usize;
                    assert_eq!(table.contains(x), reachable);
                    let ids = table.restore(x);
                    assert_eq!(ids.is_some(), reachable);
                    if let Some(ids) = ids {
                        assert_sum(&a, ids, x);
                    }
                }
            }
        }
    }

    #[test]
    fn test_max_subset_sum() {
        let check = |a: &[usize], limit: usize| {
            let (sum, ids) = max_subset_sum(a, limit);
            assert_sum(a, ids, sum);
            assert_eq!(naive(a, limit).iter_ones().last(), Some(sum));
        };
        let mut rng = Xorshift::default();
        for_each_case(300_000, |a| {
            let sum: usize = a.iter().sum();
            let max = a.iter().copied().max().unwrap_or(0);
            check(a, 0);
            for _ in 0..3 {
                for bound in [max / 4, 2 * max, 4 * max, 16 * max, sum / 4, sum.min(30000)] {
                    check(a, rng.random(0..=bound));
                }
            }
            // One weight fills the limit exactly.
            for i in 0..a.len().min(8) {
                let mut a = a.to_vec();
                a[i] = rng.random(0..=4 * max);
                check(&a, a[i]);
            }
        });
        // After one of the heavy weights is fixed, the other no longer fits.
        let mut a: Vec<_> = (0..130).map(|i| 2 * (i % 20) + 2 + i % 2).collect();
        a.extend([3700, 3701]);
        check(&a, 7100);
        for a in distinct_weights(260) {
            let sum: usize = a.iter().sum();
            for limit in [sum / 100, sum / 30, sum / 8] {
                check(&a, limit);
            }
        }
        // Large limits, including totals that overflow.
        for n in (1..=10).cycle().take(40) {
            for bits in [28, 40, 60] {
                rand!(rng, a: [0..=1usize << bits; n], x: 0..=3usize << (bits - 1), y: 0..=8usize);
                let ends = a.iter().map(|&x| {
                    if x % 2 == 0 {
                        x % 9
                    } else {
                        usize::MAX - x % 9
                    }
                });
                let half = a[..n / 2].iter().sum();
                for (a, limit) in [(ends.collect(), usize::MAX - y), (a.clone(), x), (a, half)] {
                    let (sum, ids) = max_subset_sum(&a, limit);
                    assert_sum(&a, ids, sum);
                    let feasible = subset_sums(&a).into_iter().filter(|&s| s <= limit as u128);
                    assert_eq!(Some(sum as u128), feasible.max());
                }
            }
        }
        // Times take 32 bits, and no more than two weights fit.
        let a: Vec<_> = (80_000..145_535).map(|x| 4 * x + x % 2).collect();
        let (sum, ids) = max_subset_sum(&a, 650_003);
        assert_eq!(sum, 650_002);
        assert_sum(&a, ids, sum);
    }
}
