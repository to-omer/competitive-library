#[derive(Clone, Debug)]
pub struct RangeMinimumQuery<T, const BLOCK_SIZE: usize = 8> {
    data: Vec<T>,
    suffix: Vec<T>,
    prefix: Vec<T>,
    table: Vec<T>,
    blocks: usize,
}

impl<T> RangeMinimumQuery<T>
where
    T: Ord + Copy,
{
    pub fn new(data: Vec<T>) -> Self {
        Self::with_block_size(data)
    }

    /// A larger nonzero block reduces the sparse table at the cost of scanning
    /// up to one block when both endpoints fall in it. The default is 8.
    pub fn with_block_size<const BLOCK_SIZE: usize>(
        data: Vec<T>,
    ) -> RangeMinimumQuery<T, BLOCK_SIZE> {
        let n = data.len();
        let blocks = n.div_ceil(BLOCK_SIZE);
        if blocks <= 1 {
            return RangeMinimumQuery {
                data,
                suffix: vec![],
                prefix: vec![],
                table: vec![],
                blocks,
            };
        }
        let levels = usize::BITS as usize - blocks.leading_zeros() as usize;
        let mut table = vec![data[0]; levels * blocks];
        let mut prefix = data.clone();
        for (minimum, block) in table.iter_mut().zip(prefix.chunks_mut(BLOCK_SIZE)) {
            let mut acc = block[0];
            for x in &mut block[1..] {
                acc = acc.min(*x);
                *x = acc;
            }
            *minimum = acc;
        }
        let mut suffix = data.clone();
        for block in suffix.chunks_mut(BLOCK_SIZE) {
            let (last, rest) = block.split_last_mut().unwrap();
            let mut acc = *last;
            for x in rest.iter_mut().rev() {
                acc = acc.min(*x);
                *x = acc;
            }
        }
        for level in 1..levels {
            let current = level * blocks;
            let previous = current - blocks;
            let half = 1 << (level - 1);
            for i in 0..blocks - (1 << level) + 1 {
                table[current + i] = if table[previous + i] < table[previous + i + half] {
                    table[previous + i]
                } else {
                    table[previous + i + half]
                };
            }
        }

        RangeMinimumQuery {
            data,
            suffix,
            prefix,
            table,
            blocks,
        }
    }
}

impl<T, const BLOCK_SIZE: usize> RangeMinimumQuery<T, BLOCK_SIZE>
where
    T: Ord + Copy,
{
    #[inline]
    pub fn fold(&self, l: usize, r: usize) -> T {
        let r = r - 1;
        let left_block = l / BLOCK_SIZE;
        let right_block = r / BLOCK_SIZE;
        if left_block + 1 < right_block {
            let middle_blocks = right_block - left_block - 1;
            let level = middle_blocks.ilog2() as usize;
            let offset = level * self.blocks;
            self.suffix[l]
                .min(self.prefix[r])
                .min(self.table[offset + left_block + 1])
                .min(self.table[offset + right_block - (1 << level)])
        } else if left_block < right_block {
            self.suffix[l].min(self.prefix[r])
        } else if BLOCK_SIZE <= 8 && size_of::<T>() <= 8 {
            // Equal-length windows from both ends may overlap.
            let a = &self.data[l..=r];
            let n = a.len();
            let mut x = a[0].min(a[n - 1]);
            if n > 2 {
                x = x.min(a[1]).min(a[n - 2]);
                if n > 4 {
                    x = x.min(a[2].min(a[3])).min(a[n - 3].min(a[n - 4]));
                }
            }
            x
        } else {
            *self.data[l..=r].iter().min().unwrap()
        }
    }
}

impl<T, const BLOCK_SIZE: usize> RangeMinimumQuery<T, BLOCK_SIZE> {
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rand,
        tools::{NotEmptySegment as Nes, Xorshift},
    };

    #[test]
    fn test_range_minimum_query() {
        let mut rng = Xorshift::default();
        for n in 0..=200 {
            rand!(rng, arr: [-1000i64..=1000; n]);
            let rmq = RangeMinimumQuery::new(arr.clone());
            let narrow = RangeMinimumQuery::with_block_size::<3>(arr.clone());
            assert_eq!(narrow.as_slice(), arr);
            if n == 0 {
                continue;
            }
            for _ in 0..200 {
                rand!(rng, (l, r): Nes(n));
                let expected = arr[l..r].iter().min().cloned().unwrap();
                assert_eq!(rmq.fold(l, r), expected);
                assert_eq!(narrow.fold(l, r), expected);
            }
        }
    }
}
