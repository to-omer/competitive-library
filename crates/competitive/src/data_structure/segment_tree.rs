use super::{AbelianMonoid, Monoid, RangeBoundsExt, advise_huge_pages};
use std::{
    fmt::{self, Debug, Formatter},
    ops::RangeBounds,
};

/// Point assignments, ordered range folds and searches in O(log n) for any monoid,
/// using 2n values. The leaves are available as a slice.
///
/// `DarySegmentTree` is faster when a block kernel exists and no search is needed.
/// `BinaryIndexedTree` uses half the memory for commutative point additions.
pub struct SegmentTree<M>
where
    M: Monoid,
{
    n: usize,
    seg: Vec<M::T>,
}

impl<M> Clone for SegmentTree<M>
where
    M: Monoid,
{
    fn clone(&self) -> Self {
        Self {
            n: self.n,
            seg: self.seg.clone(),
        }
    }
}

impl<M> Debug for SegmentTree<M>
where
    M: Monoid<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("SegmentTree")
            .field("n", &self.n)
            .field("seg", &self.seg)
            .finish()
    }
}

impl<M> SegmentTree<M>
where
    M: Monoid,
{
    pub fn new(n: usize) -> Self {
        let seg = vec![M::unit(); 2 * n];
        Self { n, seg }
    }
    pub fn from_vec(mut seg: Vec<M::T>) -> Self {
        let n = seg.len();
        seg.reserve(n);
        advise_huge_pages(&mut seg);
        seg.resize(2 * n, M::unit());
        seg.rotate_left(n);
        for i in (1..n).rev() {
            seg[i] = M::operate(&seg[2 * i], &seg[2 * i + 1]);
        }
        Self { n, seg }
    }
    pub fn set(&mut self, k: usize, x: M::T) {
        assert!(k < self.n);
        let mut k = k + self.n;
        self.seg[k] = x;
        k /= 2;
        while k > 0 {
            self.seg[k] = M::operate(&self.seg[2 * k], &self.seg[2 * k + 1]);
            k /= 2;
        }
    }
    pub fn clear(&mut self, k: usize) {
        self.set(k, M::unit());
    }
    pub fn update(&mut self, k: usize, x: M::T) {
        assert!(k < self.n);
        let mut k = k + self.n;
        self.seg[k] = M::operate(&self.seg[k], &x);
        k /= 2;
        while k > 0 {
            self.seg[k] = M::operate(&self.seg[2 * k], &self.seg[2 * k + 1]);
            k /= 2;
        }
    }
    pub fn get(&self, k: usize) -> M::T {
        assert!(k < self.n);
        self.seg[k + self.n].clone()
    }
    pub fn fold<R>(&self, range: R) -> M::T
    where
        R: RangeBounds<usize>,
    {
        let range = range.to_range_bounded(0, self.n).expect("invalid range");
        let mut l = range.start + self.n;
        let mut r = range.end + self.n;
        if l >= r {
            return M::unit();
        }
        // Split between the two leaves just outside the range. Each low bit
        // then spans a whole subtree without crossing the split.
        let mid = r & (usize::MAX << ((l - 1) ^ r).ilog2());
        let mut vl = M::unit();
        let mut vr = M::unit();
        while l < mid {
            vl = M::operate(&vl, &self.seg[l >> l.trailing_zeros()]);
            l += l & l.wrapping_neg();
        }
        while r > mid {
            vr = M::operate(&self.seg[(r >> r.trailing_zeros()) - 1], &vr);
            r &= r - 1;
        }
        M::operate(&vl, &vr)
    }
    fn partition_point_perfect<P>(
        &self,
        mut pos: usize,
        mut acc: M::T,
        mut pred: P,
    ) -> (usize, M::T)
    where
        P: FnMut(&M::T) -> bool,
    {
        while pos < self.n {
            pos <<= 1;
            let nacc = M::operate(&acc, &self.seg[pos]);
            if pred(&nacc) {
                acc = nacc;
                pos += 1;
            }
        }
        (pos - self.n, acc)
    }
    fn rpartition_point_perfect<P>(
        &self,
        mut pos: usize,
        mut acc: M::T,
        mut pred: P,
    ) -> (usize, M::T)
    where
        P: FnMut(&M::T) -> bool,
    {
        while pos < self.n {
            pos = pos * 2 + 1;
            let nacc = M::operate(&self.seg[pos], &acc);
            if pred(&nacc) {
                acc = nacc;
                pos -= 1;
            }
        }
        (pos - self.n, acc)
    }
    pub fn partition_point_acc<P>(&self, left: usize, mut pred: P) -> usize
    where
        P: FnMut(&M::T) -> bool,
    {
        let mut l = left + self.n;
        let r = 2 * self.n;
        let mut k = 0usize;
        let mut acc = M::unit();
        while l < r >> k {
            if l & 1 != 0 {
                let nacc = M::operate(&acc, &self.seg[l]);
                if !pred(&nacc) {
                    return self.partition_point_perfect(l, acc, pred).0;
                }
                acc = nacc;
                l += 1;
            }
            l >>= 1;
            k += 1;
        }
        for k in (0..k).rev() {
            let r = r >> k;
            if r & 1 != 0 {
                let nacc = M::operate(&acc, &self.seg[r - 1]);
                if !pred(&nacc) {
                    return self.partition_point_perfect(r - 1, acc, pred).0;
                }
                acc = nacc;
            }
        }
        self.n
    }
    pub fn rpartition_point_acc<P>(&self, right: usize, mut pred: P) -> usize
    where
        P: FnMut(&M::T) -> bool,
    {
        let mut l = self.n;
        let mut r = right + self.n;
        let mut c = 0usize;
        let mut k = 0usize;
        let mut acc = M::unit();
        while l >> k < r {
            c <<= 1;
            if l & (1 << k) != 0 {
                l += 1 << k;
                c += 1;
            }
            if r & 1 != 0 {
                r -= 1;
                let nacc = M::operate(&self.seg[r], &acc);
                if !pred(&nacc) {
                    return self.rpartition_point_perfect(r, acc, pred).0 + 1;
                }
                acc = nacc;
            }
            r >>= 1;
            k += 1;
        }
        for k in (0..k).rev() {
            if c & 1 != 0 {
                l -= 1 << k;
                let l = l >> k;
                let nacc = M::operate(&self.seg[l], &acc);
                if !pred(&nacc) {
                    return self.rpartition_point_perfect(l, acc, pred).0 + 1;
                }
                acc = nacc;
            }
            c >>= 1;
        }
        0
    }
    pub fn as_slice(&self) -> &[M::T] {
        &self.seg[self.n..]
    }
}
impl<M> SegmentTree<M>
where
    M: AbelianMonoid,
{
    pub fn fold_all(&self) -> M::T {
        self.seg[1].clone()
    }
}

#[cfg(kani)]
mod verification {
    use super::*;
    use crate::algebra::{
        AdditiveOperation, LogicalLinearOperation, MaxOperation, PrefixFoldOperation,
        ReverseOperation,
    };

    type PrefixMaximum = PrefixFoldOperation<AdditiveOperation<i16>, MaxOperation<i16>>;

    macro_rules! proof_partition {
        ($name:ident, $n:literal, $operation:ty, $method:ident, $reverse:literal) => {
            #[kani::proof]
            #[kani::unwind(10)]
            fn $name() {
                let values: [i8; $n] = kani::any();
                let boundary: u8 = kani::any();
                let limit: i16 = kani::any();
                kani::assume(boundary <= $n && limit >= 0);
                let tree = SegmentTree::<$operation>::from_vec(
                    values.into_iter().map(|x| PrefixMaximum::from_value(x as i16)).collect(),
                );
                let actual = tree.$method(boundary as usize, |&(_, maximum)| maximum <= limit);
                let mut expected = boundary as usize;
                let mut sum = 0i16;
                if $reverse {
                    for i in (0..boundary as usize).rev() {
                        sum += values[i] as i16;
                        if sum > limit {
                            break;
                        }
                        expected = i;
                    }
                } else {
                    for i in boundary as usize..$n {
                        sum += values[i] as i16;
                        if sum > limit {
                            break;
                        }
                        expected = i + 1;
                    }
                }
                kani::assert(
                    actual == expected,
                    concat!(
                        "For every ", $n, "-element i8 array and every nonnegative i16 limit, ",
                        stringify!($method),
                        " returns the maximal interval whose running sums from the search endpoint stay within the limit; signed values make the prefix-maximum monoid noncommutative",
                    ),
                );
                kani::cover!(actual == boundary as usize && boundary > 0 && boundary < $n);
                kani::cover!(actual == if $reverse { 0 } else { $n });
                kani::cover!(values[0] == -1 && values[1] == 1 && limit == 0);
            }
        };
    }

    proof_partition!(
        proof_partition_five,
        5,
        PrefixMaximum,
        partition_point_acc,
        false
    );
    proof_partition!(
        proof_rpartition_five,
        5,
        ReverseOperation<PrefixMaximum>,
        rpartition_point_acc,
        true
    );

    macro_rules! proof_fold {
        ($name:ident, $len:literal) => {
            #[kani::proof]
            #[kani::unwind(9)]
            fn $name() {
                let values: [(u8, u8); $len] = kani::any();
                let mut tree = SegmentTree::<LogicalLinearOperation<u8>>::from_vec(values.to_vec());
                let index: usize = kani::any();
                let left: usize = kani::any();
                let right: usize = kani::any();
                kani::assume(index < $len && left <= right && right <= $len);
                let change: (u8, u8) = kani::any();
                let action: u8 = kani::any();
                kani::assume(action <= 2);
                match action {
                    0 => tree.set(index, change),
                    1 => tree.update(index, change),
                    _ => tree.clear(index),
                }
                let input: u8 = kani::any();
                let mut expected = input;
                for i in left..right {
                    if i != index || action == 1 {
                        expected = LogicalLinearOperation::eval(&values[i], &expected);
                    }
                    if i == index && action != 2 {
                        expected = LogicalLinearOperation::eval(&change, &expected);
                    }
                }
                kani::assert(
                    LogicalLinearOperation::eval(&tree.fold(left..right), &input) == expected,
                    concat!(
                        "For all ",
                        stringify!($len),
                        " u8 bitwise affine maps, every set/update/clear and every valid range, SegmentTree folds in left-to-right composition order, including empty ranges"
                    ),
                );
                kani::cover!(left == right);
                kani::cover!(left == 0 && right == $len && action == 2);
                kani::cover!(
                    action == 1
                        && left <= index
                        && index < right
                        && LogicalLinearOperation::eval(
                            &change,
                            &LogicalLinearOperation::eval(&values[index], &input),
                        ) != LogicalLinearOperation::eval(
                            &values[index],
                            &LogicalLinearOperation::eval(&change, &input),
                        )
                );
            }
        };
    }

    proof_fold!(proof_fold_three, 3);
    proof_fold!(proof_fold_four, 4);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, MaxOperation},
        algorithm::SliceBisectExt as _,
        rand,
        tools::{NotEmptySegment as Nes, Xorshift},
    };

    const N: usize = 1_000;
    const Q: usize = 10_000;
    const A: i64 = 1_000_000_000;

    #[test]
    fn test_segment_tree() {
        let mut rng = Xorshift::default();
        let mut arr = vec![0; N + 1];
        let mut seg = SegmentTree::<AdditiveOperation<_>>::new(N);
        for (k, v) in rng.random_iter((..N, 1..=A)).take(Q) {
            seg.set(k, v);
            arr[k + 1] = v;
        }
        for i in 0..N {
            arr[i + 1] += arr[i];
        }
        for i in 0..N {
            for j in i + 1..N + 1 {
                assert_eq!(seg.fold(i..j), arr[j] - arr[i]);
            }
        }
        for (left, v) in rng.random_iter((..=N, 1..=A * N as i64)).take(Q) {
            assert_eq!(
                seg.partition_point_acc(left, |&x| x < v),
                arr[left + 1..].position_bisect(|&x| x - arr[left] >= v) + left
            );
        }
        for (right, v) in rng.random_iter((..=N, 1..=A)).take(Q) {
            assert_eq!(
                seg.rpartition_point_acc(right, |&x| x < v),
                arr[..right].rposition_bisect(|&x| arr[right] - x >= v)
            );
        }

        rand!(rng, mut arr: [-A..=A; N]);
        let mut seg = SegmentTree::<MaxOperation<_>>::from_vec(arr.clone());
        for (k, v) in rng.random_iter((..N, -A..=A)).take(Q) {
            seg.set(k, v);
            arr[k] = v;
        }
        for (l, r) in rng.random_iter(Nes(N)).take(Q) {
            let res = arr[l..r].iter().max().cloned().unwrap_or_default();
            assert_eq!(seg.fold(l..r), res);
        }
    }
}
