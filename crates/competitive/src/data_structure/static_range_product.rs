use super::{DisjointSparseTable, SemiGroup};
use std::fmt::{self, Debug, Formatter};

const BLOCK_SIZE: usize = 16;

/// Keeps a disjoint sparse table only for whole blocks. Uses less space
/// than `DisjointSparseTable` but scans up to one block for short ranges.
#[derive(Clone)]
pub struct StaticRangeProduct<S>
where
    S: SemiGroup,
{
    data: Vec<S::T>,
    prefix: Vec<S::T>,
    suffix: Vec<S::T>,
    between: DisjointSparseTable<S>,
}

impl<S> Debug for StaticRangeProduct<S>
where
    S: SemiGroup<T: Debug>,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("StaticRangeProduct")
            .field("data", &self.data)
            .field("prefix", &self.prefix)
            .field("suffix", &self.suffix)
            .field("between", &self.between)
            .finish()
    }
}

impl<S> StaticRangeProduct<S>
where
    S: SemiGroup,
{
    pub fn new(data: Vec<S::T>) -> Self {
        if data.len() <= BLOCK_SIZE {
            return Self {
                data,
                prefix: Vec::new(),
                suffix: Vec::new(),
                between: DisjointSparseTable::new(Vec::new()),
            };
        }
        let mut prefix = data.clone();
        let mut suffix = data.clone();
        let mut products = Vec::with_capacity(data.len() / BLOCK_SIZE);
        let (front, tail) = prefix.as_chunks_mut::<BLOCK_SIZE>();
        let (back, _) = suffix.as_chunks_mut::<BLOCK_SIZE>();
        for (pre, suf) in front.iter_mut().zip(back) {
            for i in 1..BLOCK_SIZE {
                pre[i] = S::operate(&pre[i - 1], &pre[i]);
                let j = BLOCK_SIZE - i;
                suf[j - 1] = S::operate(&suf[j - 1], &suf[j]);
            }
            products.push(suf[0].clone());
        }
        for i in 1..tail.len() {
            tail[i] = S::operate(&tail[i - 1], &tail[i]);
        }
        Self {
            data,
            prefix,
            suffix,
            between: DisjointSparseTable::new(products),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    #[inline]
    pub fn get(&self, index: usize) -> &S::T {
        &self.data[index]
    }

    #[inline]
    pub fn fold(&self, l: usize, r: usize) -> S::T {
        assert!(l < r);
        assert!(r <= self.data.len());
        let bl = l / BLOCK_SIZE;
        let br = (r - 1) / BLOCK_SIZE;
        if bl == br {
            let mut res = self.data[l].clone();
            for y in &self.data[l + 1..r] {
                res = S::operate(&res, y);
            }
            return res;
        }
        let mut res = self.suffix[l].clone();
        if bl + 1 < br {
            res = S::operate(&res, &self.between.fold(bl + 1, br));
        }
        S::operate(&res, &self.prefix[r - 1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AdditiveOperation, ConcatenateOperation, MinOperation},
        tools::Xorshift,
    };

    fn assert_all_ranges<S>(data: Vec<S::T>)
    where
        S: SemiGroup,
        S::T: Debug + PartialEq,
    {
        let table = StaticRangeProduct::<S>::new(data.clone());
        assert_eq!(table.len(), data.len());
        assert_eq!(table.is_empty(), data.is_empty());
        for (i, x) in data.iter().enumerate() {
            assert_eq!(table.get(i), x);
        }
        for l in 0..data.len() {
            let mut expected = data[l].clone();
            assert_eq!(table.fold(l, l + 1), expected);
            for r in l + 2..=data.len() {
                expected = S::operate(&expected, &data[r - 1]);
                assert_eq!(table.fold(l, r), expected);
            }
        }
    }

    #[test]
    fn test_static_range_product_randomized_exhaustive() {
        let mut rng = Xorshift::default();
        let mut sizes = vec![0, 1, 15, 16, 17, 31, 32, 33, 47, 48, 49, 63, 64, 65];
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
