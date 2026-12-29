use super::{AbelianGroup, AbelianMonoid, RangeBoundsExt};
use std::{
    fmt,
    ops::{Range, RangeBounds},
};

/// Online point updates and prefix products for a commutative monoid on a sparse grid.
/// A commutative group also supports rectangle products. Operations take O(log H log W).
/// Use `BinaryIndexedTree2D` for dense grids, `CompressedBinaryIndexedTree2d`
/// for known update coordinates, or `PointAddRectangleFold` for a batch.
pub struct SparseBinaryIndexedTree2D<M>
where
    M: AbelianMonoid,
{
    h: usize,
    w: usize,
    root: Node<usize, M::T, Column<M::T>>,
}

impl<M> Clone for SparseBinaryIndexedTree2D<M>
where
    M: AbelianMonoid,
{
    fn clone(&self) -> Self {
        Self {
            h: self.h,
            w: self.w,
            root: self.root.clone(),
        }
    }
}

impl<M> fmt::Debug for SparseBinaryIndexedTree2D<M>
where
    M: AbelianMonoid<T: fmt::Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SparseBinaryIndexedTree2D")
            .field("h", &self.h)
            .field("w", &self.w)
            .field("root", &self.root)
            .finish()
    }
}

impl<M> SparseBinaryIndexedTree2D<M>
where
    M: AbelianMonoid,
{
    pub fn new(h: usize, w: usize) -> Self {
        Self {
            h,
            w,
            root: Node::Leaf(Vec::new()),
        }
    }

    pub fn dimensions(&self) -> [usize; 2] {
        [self.h, self.w]
    }

    pub fn update(&mut self, i: usize, j: usize, value: M::T) {
        assert!(i < self.h && j < self.w);
        self.root.update::<M>(
            first_bit(self.h),
            (i, j),
            value,
            || Column::Leaf(Vec::new()),
            |sum, y, v| {
                sum.update::<M>(
                    first_bit(self.w),
                    (y, ()),
                    v.clone(),
                    M::unit,
                    |a, (), b| M::operate_assign(a, b),
                );
            },
        );
    }

    pub fn accumulate0(&self, i: usize, j: usize) -> M::T {
        assert!(i <= self.h && j <= self.w);
        self.root
            .prefix::<M>(i, |sum| sum.accumulate0::<M>(j), |y| y < j)
    }

    pub fn accumulate(&self, i: usize, j: usize) -> M::T {
        self.accumulate0(i + 1, j + 1)
    }
}

impl<G> SparseBinaryIndexedTree2D<G>
where
    G: AbelianGroup,
{
    pub fn fold<R0, R1>(&self, rows: R0, cols: R1) -> G::T
    where
        R0: RangeBounds<usize>,
        R1: RangeBounds<usize>,
    {
        let rows = rows.to_range_bounded(0, self.h).expect("invalid range");
        let cols = cols.to_range_bounded(0, self.w).expect("invalid range");
        if rows.is_empty() || cols.is_empty() {
            return G::unit();
        }
        self.root.fold::<G>(
            &rows,
            |sum| sum.fold::<G>(&cols, Clone::clone, |()| true),
            |y| cols.contains(&y),
        )
    }

    pub fn get(&self, i: usize, j: usize) -> G::T {
        self.fold(i..=i, j..=j)
    }

    pub fn set(&mut self, i: usize, j: usize, value: G::T) {
        self.update(i, j, G::rinv_operate(&value, &self.get(i, j)));
    }
}

type Column<T> = Node<(), T, T>;

impl<T> Column<T>
where
    T: Clone,
{
    fn accumulate0<M>(&self, j: usize) -> T
    where
        M: AbelianMonoid<T = T>,
    {
        self.prefix::<M>(j, Clone::clone, |()| true)
    }
}

fn first_bit(n: usize) -> usize {
    1 << n.saturating_sub(1).max(1).ilog2()
}

// Each midpoint stores precisely the Fenwick cell ending there (its left half).
// Delay constructing cells while the sorted points fit in a small leaf.
#[derive(Clone, Debug)]
enum Node<Y, T, S> {
    Leaf(Vec<((usize, Y), T)>),
    Branch {
        mid: usize,
        sum: S,
        children: Box<[Self; 2]>,
    },
}

impl<Y, T, S> Node<Y, T, S>
where
    Y: Copy + Ord,
    T: Clone,
{
    fn update<M>(
        &mut self,
        mut bit: usize,
        key: (usize, Y),
        value: T,
        make: impl Fn() -> S,
        add: impl Fn(&mut S, Y, &T),
    ) where
        M: AbelianMonoid<T = T>,
    {
        let mut node = self;
        // Every endpoint except the upper bound of a full power-of-two grid
        // is already a midpoint. Only that last coordinate needs an extra level.
        let last = bit | (bit - 1);
        while bit > 0 || key.0 == last {
            if let Self::Leaf(points) = node {
                let pos = points.partition_point(|p| p.0 < key);
                if pos < points.len() && points[pos].0 == key {
                    M::operate_assign(&mut points[pos].1, &value);
                    return;
                }
                if points.len() < 96 {
                    points.insert(pos, (key, value));
                    return;
                }
                let mut sum = make();
                let mid = if bit == 0 {
                    key.0 + 1
                } else {
                    (key.0 & !(bit - 1)) | bit
                };
                let split = points.partition_point(|p| p.0.0 < mid);
                let right = points.split_off(split);
                for &((_, y), ref v) in points.iter() {
                    add(&mut sum, y, v);
                }
                *node = Self::Branch {
                    mid,
                    sum,
                    children: Box::new([Self::Leaf(std::mem::take(points)), Self::Leaf(right)]),
                };
            }
            match node {
                Self::Branch { mid, sum, children } => {
                    let right = key.0 >= *mid;
                    if !right {
                        add(sum, key.1, &value);
                    }
                    if bit == 0 {
                        return;
                    }
                    node = &mut children[right as usize];
                    bit >>= 1;
                }
                Self::Leaf(_) => unreachable!(),
            }
        }
    }

    fn fold<G>(
        &self,
        range: &Range<usize>,
        project: impl Fn(&S) -> T,
        include: impl Fn(Y) -> bool,
    ) -> T
    where
        G: AbelianGroup<T = T>,
    {
        let mut node = self;
        while let Self::Branch { mid, children, .. } = node {
            if range.start < *mid && *mid <= range.end {
                break;
            }
            node = &children[(range.start >= *mid) as usize];
        }
        if let Self::Leaf(points) = node {
            let mut acc = G::unit();
            for &((x, y), ref v) in points {
                if x >= range.end {
                    break;
                }
                if x >= range.start && include(y) {
                    G::operate_assign(&mut acc, v);
                }
            }
            return acc;
        }
        G::rinv_operate(
            &node.prefix::<G>(range.end, &project, &include),
            &node.prefix::<G>(range.start, &project, &include),
        )
    }

    fn prefix<M>(&self, end: usize, project: impl Fn(&S) -> T, include: impl Fn(Y) -> bool) -> T
    where
        M: AbelianMonoid<T = T>,
    {
        let mut node = self;
        let mut acc = M::unit();
        while let Self::Branch { mid, sum, children } = node {
            let right = end >= *mid;
            if right {
                M::operate_assign(&mut acc, &project(sum));
                if end == *mid {
                    return acc;
                }
            }
            node = &children[right as usize];
        }
        if let Self::Leaf(points) = node {
            for &((x, y), ref v) in points {
                if x >= end {
                    break;
                }
                if include(y) {
                    M::operate_assign(&mut acc, v);
                }
            }
        }
        acc
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{algebra::AdditiveOperation, tools::Xorshift};
    use std::collections::BTreeMap;

    #[test]
    fn test_sparse_binary_indexed_tree_2d() {
        let mut rng = Xorshift::default();
        for (h, w) in [
            (0, 0),
            (1, 1),
            (1, 4096),
            (4096, 1),
            (512, 257),
            (513, 257),
            (usize::MAX, usize::MAX),
        ] {
            let mut bit = SparseBinaryIndexedTree2D::<AdditiveOperation<i64>>::new(h, w);
            assert_eq!(bit.dimensions(), [h, w]);
            let mut a = BTreeMap::new();
            assert_eq!(bit.fold(.., ..), 0);
            if h == 0 || w == 0 {
                continue;
            }
            for step in 0..3072 {
                let (i, j) = match step % 6 {
                    _ if h == 512 && step < 128 => (h - 1, step % w),
                    _ if h == 512 && step == 128 => (h - 2, 0),
                    _ if h == 513 && step < 128 => (0, step % w),
                    _ if h == 513 && step == 128 => (1, 0),
                    0 => (0, 0),
                    1 => (h - 1, w - 1),
                    2 => (h / 2, step % w),
                    _ => rng.random((..h, ..w)),
                };
                let v = rng.random(-100..=100);
                if step % 2 == 0 {
                    bit.update(i, j, v);
                    *a.entry((i, j)).or_default() += v;
                } else {
                    bit.set(i, j, v);
                    a.insert((i, j), v);
                }
                assert_eq!(bit.get(i, j), a[&(i, j)]);
                let (x, y) = rng.random((..h, ..w));
                let rows = i.min(x)..i.max(x) + 1;
                let cols = j.min(y)..j.max(y) + 1;
                let mut rect = 0;
                let mut prefix = 0;
                for (&(r, c), &v) in &a {
                    if rows.contains(&r) && cols.contains(&c) {
                        rect += v;
                    }
                    if r <= x && c <= y {
                        prefix += v;
                    }
                }
                assert_eq!(bit.fold(rows, cols), rect);
                assert_eq!(bit.accumulate(x, y), prefix);
            }
            assert_eq!(bit.fold(h..0, ..), 0);
            assert_eq!(bit.fold(.., w..0), 0);
        }
    }
}
