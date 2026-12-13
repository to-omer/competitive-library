use super::{
    BinaryIndexedTree, Bounded, Complex, MinOperation, RadixSortKey, SliceSortExt, UnionFind, Zero,
};
use std::ops::{Add, Neg, Sub};

pub fn manhattan_mst<T>(ps: &[Complex<T>]) -> (T, Vec<(usize, usize)>)
where
    T: Copy
        + RadixSortKey
        + std::ops::Not<Output = T>
        + Ord
        + Bounded
        + Zero
        + Add<Output = T>
        + Sub<Output = T>
        + Neg<Output = T>,
{
    let n = ps.len();
    let mut edges = Vec::with_capacity(n * 4);
    let mut order = Vec::with_capacity(n);
    let mut sweep = Vec::with_capacity(n);
    for transpose in [false, true] {
        order.clear();
        order.extend(ps.iter().enumerate().map(|(i, &p)| {
            let p = if transpose { p.transpose() } else { p };
            (p.im, p.re, i)
        }));
        order.radix_sort_by_key(|p| !p.0);
        for reflect in [false, true] {
            sweep.clear();
            let mut rank = 0;
            for (j, &(y, x, i)) in order.iter().enumerate() {
                if j > 0 && order[j - 1].0 != y {
                    rank = j;
                }
                let x = if reflect { -x } else { x };
                sweep.push((y - x, y + x, rank, i));
            }
            // On the diagonal the greater y must be processed first.
            sweep.radix_sort_by_key(|p| p.0);
            let mut bit = BinaryIndexedTree::<MinOperation<(T, usize)>>::new(n);
            for &(_, v, rank, i) in &sweep {
                let best = bit.accumulate(rank);
                if best.1 != usize::MAX {
                    edges.push((best.0 - v, i, best.1));
                }
                bit.update_while(rank, (v, i), PartialOrd::gt);
            }
        }
    }
    edges.radix_sort_by_key(|p| p.0);
    let mut uf = UnionFind::new(n);
    let mut tree = Vec::with_capacity(n.saturating_sub(1));
    let mut weight = T::zero();
    for (w, i, j) in edges {
        if uf.unite(i, j) {
            weight = weight + w;
            tree.push((i, j));
            if tree.len() + 1 == n {
                break;
            }
        }
    }
    (weight, tree)
}
