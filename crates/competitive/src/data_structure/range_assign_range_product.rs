use super::{Monoid, RangeBoundsExt};
use std::{
    fmt::{self, Debug, Formatter},
    ops::{Range, RangeBounds},
};

/// Range assignment and ordered products in O(log n) monoid operations, with O(n) storage.
/// Keys need no equality test. Use `DaryLazySegmentTree<DaryAssignCompositeKernel>`
/// for affine maps modulo 998244353, `RangeMap` or `DenseRangeMap` to enumerate runs,
/// and `LazySegmentTree` for other actions or partition searches.
pub struct RangeAssignRangeProduct<M>
where
    M: Monoid,
{
    len: usize,
    seg: Vec<M::T>,
    uniform: Vec<bool>,
}

impl<M> Clone for RangeAssignRangeProduct<M>
where
    M: Monoid,
{
    fn clone(&self) -> Self {
        Self {
            len: self.len,
            seg: self.seg.clone(),
            uniform: self.uniform.clone(),
        }
    }
}

impl<M> Debug for RangeAssignRangeProduct<M>
where
    M: Monoid<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("RangeAssignRangeProduct")
            .field("len", &self.len)
            .field("seg", &self.seg)
            .field("uniform", &self.uniform)
            .finish()
    }
}

impl<M> RangeAssignRangeProduct<M>
where
    M: Monoid,
{
    pub fn new(len: usize) -> Self {
        let n = len.next_power_of_two();
        Self {
            len,
            seg: vec![M::unit(); 2 * n],
            uniform: vec![false; n],
        }
    }

    pub fn from_keys(keys: impl ExactSizeIterator<Item = M::T>) -> Self {
        let len = keys.len();
        let n = len.next_power_of_two();
        let mut seg = vec![M::unit(); n];
        seg.extend(keys);
        seg.resize(2 * n, M::unit());
        for k in (1..n).rev() {
            seg[k] = M::operate(&seg[k * 2], &seg[k * 2 + 1]);
        }
        Self {
            len,
            seg,
            uniform: vec![false; n],
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn update<R>(&mut self, range: R, value: M::T)
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.len).expect("invalid range");
        if range.is_empty() {
            return;
        }
        let n = self.uniform.len();
        let mut l = n + range.start;
        let mut r = n + range.end - 1;
        self.expose(l);
        self.seg[l] = value.clone();
        if l != r {
            self.expose(r);
            self.seg[r] = value.clone();
        }
        let mut power = value.clone();
        while l / 2 != r / 2 {
            if l & 1 == 0 {
                self.assign(l + 1, &value, &power);
            }
            if r & 1 == 1 {
                self.assign(r - 1, &value, &power);
            }
            l /= 2;
            r /= 2;
            self.recalc(l);
            self.recalc(r);
            if l / 2 != r / 2 {
                power = M::operate(&power, &power);
            }
        }
        while l > 1 {
            l /= 2;
            self.recalc(l);
        }
    }

    pub fn fold<R>(&self, range: R) -> M::T
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.len).expect("invalid range");
        if range.is_empty() {
            return M::unit();
        }
        self.product(1, self.uniform.len(), range)
    }
    pub fn fold_all(&self) -> M::T {
        self.seg[1].clone()
    }
    pub fn get(&self, index: usize) -> M::T {
        assert!(index < self.len);
        let leaf = self.uniform.len() + index;
        let slot = self.uniform_ancestor(leaf).map_or(leaf, |k| 2 * k);
        self.seg[slot].clone()
    }
    pub fn set(&mut self, index: usize, value: M::T) {
        assert!(index < self.len);
        let mut k = self.uniform.len() + index;
        self.expose(k);
        self.seg[k] = value;
        while k > 1 {
            k /= 2;
            self.recalc(k);
        }
    }

    fn recalc(&mut self, k: usize) {
        self.seg[k] = M::operate(&self.seg[2 * k], &self.seg[2 * k + 1]);
    }
    fn assign(&mut self, k: usize, value: &M::T, power: &M::T) {
        self.seg[k] = power.clone();
        if k < self.uniform.len() {
            // A uniform node owns its descendants, so its left child can hold the single key.
            self.uniform[k] = true;
            self.seg[k * 2] = value.clone();
        }
    }
    fn uniform_ancestor(&self, leaf: usize) -> Option<usize> {
        (1..=self.uniform.len().ilog2())
            .rev()
            .map(|h| leaf >> h)
            .find(|&k| self.uniform[k])
    }
    fn expose(&mut self, mut leaf: usize) {
        let Some(k) = self.uniform_ancestor(leaf) else {
            return;
        };
        // Only siblings survive the edit. Generate their products by repeated squaring
        // on the way up; the caller rebuilds every ancestor on the path.
        let value = self.seg[2 * k].clone();
        let mut power = value.clone();
        loop {
            self.assign(leaf ^ 1, &value, &power);
            leaf /= 2;
            self.uniform[leaf] = false;
            if leaf == k {
                break;
            }
            power = M::operate(&power, &power);
        }
    }
    fn product(&self, k: usize, width: usize, range: Range<usize>) -> M::T {
        if range.len() == width {
            return self.seg[k].clone();
        }
        if self.uniform[k] {
            return M::pow(self.seg[2 * k].clone(), range.len());
        }
        let half = width / 2;
        if range.end <= half {
            self.product(k * 2, half, range)
        } else if range.start >= half {
            self.product(k * 2 + 1, half, range.start - half..range.end - half)
        } else {
            M::operate(
                &self.product(k * 2, half, range.start..half),
                &self.product(k * 2 + 1, half, 0..range.end - half),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::ConcatenateOperation,
        tools::{WithEmptySegment, Xorshift},
    };

    #[test]
    fn test_range_assign_range_product() {
        let mut rng = Xorshift::default();
        for n in [
            0usize, 1, 2, 3, 7, 8, 9, 31, 32, 33, 127, 128, 129, 511, 512, 513,
        ] {
            for empty in [false, true] {
                let mut a: Vec<_> = (0..n)
                    .map(|i| if empty { vec![] } else { vec![i] })
                    .collect();
                let mut tree = if empty {
                    RangeAssignRangeProduct::<ConcatenateOperation<usize>>::new(n)
                } else {
                    RangeAssignRangeProduct::from_keys(a.iter().cloned())
                };
                assert_eq!(tree.len(), n);
                assert_eq!(tree.is_empty(), n == 0);
                assert_eq!(tree.fold_all(), a.concat());
                for step in 0..2560 {
                    let (i, j) = rng.random(WithEmptySegment(n));
                    let range = match step % 8 {
                        0 => 0..n,
                        1 => i..i,
                        2 => 0..i,
                        3 => j..n,
                        _ => i..j,
                    };
                    let x = vec![step, n];
                    if step % 5 == 1 && n != 0 {
                        let k = i.min(n - 1);
                        tree.set(k, x.clone());
                        a[k] = x;
                    } else {
                        tree.update(range.clone(), x.clone());
                        a[range].fill(x);
                    }
                    if step % 512 == 9 {
                        tree = tree.clone();
                    }
                    let (l, r) = rng.random(WithEmptySegment(n));
                    let query = l..r;
                    assert_eq!(tree.fold(query.clone()), a[query].concat());
                    assert_eq!(tree.fold_all(), a.concat());
                    if n != 0 {
                        let k = l.min(n - 1);
                        assert_eq!(tree.get(k), a[k]);
                    }
                }
            }
        }
    }
}
