use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommonIntervalKind {
    Leaf,
    Increasing,
    Decreasing,
    Prime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommonInterval {
    pub range: Range<usize>,
    pub parent: usize,
    pub kind: CommonIntervalKind,
}

/// Returns the strong intervals of a permutation of `0..p.len()` in preorder.
/// `parent` indexes the returned vector and is `usize::MAX` at the root. `kind` tells
/// whether the values of the children increase, decrease, or do neither from left to right.
/// Runs in linear time and space.
pub fn common_interval_decomposition(p: &[usize]) -> Vec<CommonInterval> {
    use CommonIntervalKind::{Leaf, Prime};

    let n = p.len();
    let mut inner = interval_merges(p);
    // Reversing the merges visits parents first. A linear child with the
    // same direction as its parent overlaps another common interval.
    let mut result: Vec<CommonInterval> = Vec::with_capacity(n + inner.len());
    let mut parent = usize::MAX;
    for i in 0..n {
        while parent != usize::MAX && result[parent].range.end == i {
            parent = result[parent].parent;
        }
        while let Some((_, end, kind)) = inner.pop_if(|&mut (start, _, _)| start == i) {
            if kind == Prime || parent == usize::MAX || result[parent].kind != kind {
                result.push(CommonInterval {
                    range: i..end,
                    parent,
                    kind,
                });
                parent = result.len() - 1;
            }
        }
        result.push(CommonInterval {
            range: i..i + 1,
            parent,
            kind: Leaf,
        });
    }
    result
}

fn interval_merges(p: &[usize]) -> Vec<(usize, usize, CommonIntervalKind)> {
    use CommonIntervalKind::{Decreasing, Increasing, Prime};

    #[derive(Clone, Copy)]
    struct Block {
        end: usize,
        low: usize,
        high: usize,
        multiple: bool,
    }

    let n = p.len();
    let mut length = vec![0; n + 2];
    let mut stack: Vec<Block> = Vec::with_capacity(n);
    let mut inner = Vec::with_capacity(n);
    for (i, &x) in p.iter().enumerate().rev() {
        // Only the endpoints of a run of seen values need its length.
        let left = x - length[x];
        let right = x + length[x + 2];
        length[left + 1] = right - left + 1;
        length[right + 1] = right - left + 1;
        let mut current = Block {
            end: i + 1,
            low: x,
            high: x,
            multiple: false,
        };
        while let Some(next) = stack.pop_if(|b| left <= b.low && b.high <= right) {
            let low = current.low.min(next.low);
            let high = current.high.max(next.high);
            if high - low + 1 == next.end - i {
                let kind = if next.multiple {
                    Prime
                } else if x < next.low {
                    Increasing
                } else {
                    Decreasing
                };
                inner.push((i, next.end, kind));
                current = Block {
                    end: next.end,
                    low,
                    high,
                    multiple: false,
                };
            } else {
                // A missing value lies at or beyond next.end, so no earlier
                // start can use this end. Keep its roots in the next block.
                let rest = stack.last_mut().unwrap();
                rest.low = rest.low.min(next.low);
                rest.high = rest.high.max(next.high);
                rest.multiple = true;
            }
        }
        stack.push(current);
    }
    inner
}

#[cfg(test)]
mod tests {
    use super::{CommonInterval, CommonIntervalKind::*, common_interval_decomposition};
    use crate::algorithm::SliceCombinationsExt;

    #[test]
    fn strong_intervals() {
        for n in 0..=9 {
            let mut p: Vec<_> = (0..n).collect();
            loop {
                let mut common = Vec::new();
                for l in 0..n {
                    let (mut low, mut high) = (p[l], p[l]);
                    let start = common.len();
                    for (r, &x) in p.iter().enumerate().skip(l) {
                        low = low.min(x);
                        high = high.max(x);
                        if high - low == r - l {
                            common.push(l..r + 1);
                        }
                    }
                    common[start..].reverse();
                }
                let mut expected: Vec<CommonInterval> = Vec::new();
                for a in &common {
                    if common.iter().any(|b| {
                        a.start < b.end
                            && b.start < a.end
                            && (a.start < b.start && a.end < b.end
                                || b.start < a.start && b.end < a.end)
                    }) {
                        continue;
                    }
                    let parent = expected
                        .iter()
                        .rposition(|v| v.range.end >= a.end)
                        .unwrap_or(usize::MAX);
                    expected.push(CommonInterval {
                        range: a.clone(),
                        parent,
                        kind: Leaf,
                    });
                }
                for i in 0..expected.len() {
                    let mut children = expected.iter().filter(|v| v.parent == i);
                    let Some(first) = children.next() else {
                        continue;
                    };
                    let mut last = p[first.range.start];
                    let (mut inc, mut dec) = (true, true);
                    for child in children {
                        let next = p[child.range.start];
                        inc &= last < next;
                        dec &= last > next;
                        last = next;
                    }
                    expected[i].kind = if inc {
                        Increasing
                    } else if dec {
                        Decreasing
                    } else {
                        Prime
                    };
                }
                assert_eq!(common_interval_decomposition(&p), expected, "{p:?}");
                if !p.next_permutation() {
                    break;
                }
            }
        }
    }
}
