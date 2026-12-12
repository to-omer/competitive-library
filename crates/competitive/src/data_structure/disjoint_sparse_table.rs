use super::SemiGroup;
use std::{
    fmt::{self, Debug, Formatter},
    ops::Index,
};

pub struct DisjointSparseTable<S>
where
    S: SemiGroup,
{
    table: Vec<S::T>,
    len: usize,
}

impl<S> Clone for DisjointSparseTable<S>
where
    S: SemiGroup,
{
    fn clone(&self) -> Self {
        Self {
            table: self.table.clone(),
            len: self.len,
        }
    }
}

impl<S> Debug for DisjointSparseTable<S>
where
    S: SemiGroup<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("DisjointSparseTable")
            .field("table", &self.table)
            .field("len", &self.len)
            .finish()
    }
}

impl<S> DisjointSparseTable<S>
where
    S: SemiGroup,
{
    pub fn new(mut table: Vec<S::T>) -> Self {
        let len = table.len();
        let extra_rows = len.saturating_sub(1).checked_ilog2().unwrap_or(0);
        table.reserve_exact(len * extra_rows as usize);
        for level in 1..=extra_rows {
            let half = 1 << level;
            let start = table.len();
            table.extend_from_within(..len);
            for block in table[start..].chunks_mut(2 * half) {
                // Only queries crossing the midpoint use this row.
                if block.len() <= half {
                    break;
                }
                let (left, right) = block.split_at_mut(half);
                let (last, left) = left.split_last_mut().unwrap();
                let (first, right) = right.split_first_mut().unwrap();
                let mut suffix = last.clone();
                let mut prefix = first.clone();
                let (head, tail) = left.split_at_mut(left.len() - right.len());
                for (x, y) in tail.iter_mut().rev().zip(right) {
                    suffix = S::operate(x, &suffix);
                    prefix = S::operate(&prefix, y);
                    *x = suffix.clone();
                    *y = prefix.clone();
                }
                for x in head.iter_mut().rev() {
                    suffix = S::operate(x, &suffix);
                    *x = suffix.clone();
                }
            }
        }
        Self { table, len }
    }
    #[inline]
    pub fn height(&self) -> usize {
        self.len
    }
    #[inline]
    pub fn fold_close(&self, l: usize, r: usize) -> S::T {
        debug_assert!(l < self.height());
        debug_assert!(r < self.height());
        debug_assert!(l <= r);
        if l == r {
            return self.table[l].clone();
        }
        let offset = (l ^ r).ilog2() as usize * self.len;
        S::operate(&self.table[offset + l], &self.table[offset + r])
    }
    #[inline]
    pub fn fold(&self, l: usize, r: usize) -> S::T {
        debug_assert!(l < r);
        self.fold_close(l, r - 1)
    }
}

impl<S> Index<usize> for DisjointSparseTable<S>
where
    S: SemiGroup,
{
    type Output = S::T;
    #[inline]
    fn index(&self, index: usize) -> &Self::Output {
        &self.table[index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, ConcatenateOperation, MinOperation},
        tools::Xorshift,
    };
    use std::fmt::Debug;

    fn assert_all_ranges<S>(data: Vec<S::T>)
    where
        S: SemiGroup,
        S::T: Debug + PartialEq,
    {
        let table = DisjointSparseTable::<S>::new(data.clone());
        assert_eq!(table.height(), data.len());
        for (i, x) in data.iter().enumerate() {
            assert_eq!(&table[i], x);
        }
        for l in 0..data.len() {
            let mut expected = data[l].clone();
            assert_eq!(table.fold(l, l + 1), expected);
            assert_eq!(table.fold_close(l, l), expected);
            for r in l + 2..=data.len() {
                expected = S::operate(&expected, &data[r - 1]);
                assert_eq!(table.fold(l, r), expected);
                assert_eq!(table.fold_close(l, r - 1), expected);
            }
        }
    }

    #[test]
    fn test_disjoint_sparse_table_randomized_exhaustive() {
        let mut rng = Xorshift::default();
        let mut sizes = vec![0, 1, 2, 3, 4, 5, 7, 8, 9];
        sizes.extend((0..96).map(|_| rng.random(0usize..=300)));
        for n in sizes {
            let data: Vec<i64> = (0..n).map(|_| rng.random(-1000..=1000)).collect();
            assert_all_ranges::<AdditiveOperation<i64>>(data.clone());
            assert_all_ranges::<MinOperation<i64>>(data);

            let n = n.min(80);
            let data: Vec<Vec<i32>> = (0..n).map(|_| vec![rng.random(-1000..=1000)]).collect();
            assert_all_ranges::<ConcatenateOperation<i32>>(data);
        }
    }
}
