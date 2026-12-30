use super::RootedTree;
use std::cmp::Reverse;

/// Inclusion tree of nonempty, noncrossing half-open intervals.
/// Vertex `i` is input interval `i`; the extra root is `intervals.len()`.
/// Equal intervals are nested from outermost to innermost in input order.
pub fn inclusion_tree<T>(intervals: &[(T, T)]) -> RootedTree
where
    T: Copy + Ord,
{
    let n = intervals.len();
    let mut order: Vec<_> = intervals
        .iter()
        .enumerate()
        .map(|(i, &(l, r))| (l, Reverse(r), i as u32))
        .collect();
    order.sort_unstable();
    let mut stack = Vec::with_capacity(n);
    let edges = order.into_iter().map(|(_, Reverse(r), v)| {
        while stack.last().is_some_and(|&(end, _)| end < r) {
            stack.pop();
        }
        let parent = stack.last().map_or(n, |&(_, p)| p as usize);
        stack.push((r, v));
        (v as usize, parent)
    });
    RootedTree::from_edges(n + 1, n, edges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::exhaustive_sequences;

    #[test]
    fn interval_parents() {
        let ranges: Vec<_> = (-2..2)
            .flat_map(|l| (l + 1..=2).map(move |r| (l, r)))
            .collect();
        let repeated = exhaustive_sequences(ranges.iter().copied(), 1..=2).map(|v| v.repeat(64));
        for input in exhaustive_sequences(ranges.iter().copied(), 0..=5).chain(repeated) {
            if input
                .iter()
                .any(|&(l, r)| input.iter().any(|&(a, b)| l < a && a < r && r < b))
            {
                continue;
            }
            let tree = inclusion_tree(&input);
            let parents = tree.parents();
            assert_eq!(tree.root(), input.len());
            for (i, &(l, r)) in input.iter().enumerate() {
                let expected = (0..input.len())
                    .filter(|&j| {
                        let (a, b) = input[j];
                        a <= l && r <= b && ((a, b) != (l, r) || j < i)
                    })
                    .min_by_key(|&j| (input[j].1 - input[j].0, Reverse(j)))
                    .unwrap_or(input.len());
                assert_eq!(parents[i], expected);
            }
        }
    }
}
