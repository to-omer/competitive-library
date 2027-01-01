use super::{
    ArrayOperation, BinaryIndexedTree, Invertible, RadixSortKey, Ring, SemiRing, SliceSortExt,
    prefetch_block,
};

pub struct StaticRectangleAddRectangleSum<T, R>
where
    R: SemiRing,
{
    rectangles: Vec<(T, T, T, T, R::T)>,
    queries: Vec<(T, T, T, T)>,
}

impl<T, R> StaticRectangleAddRectangleSum<T, R>
where
    R: SemiRing,
{
    /// Rectangles are `(left, bottom, right, top, weight)`.
    pub fn new(rectangles: impl IntoIterator<Item = (T, T, T, T, R::T)>) -> Self {
        Self {
            rectangles: rectangles.into_iter().collect(),
            queries: Vec::new(),
        }
    }

    /// Returns its index in `execute`'s results.
    pub fn query(&mut self, l: T, d: T, r: T, u: T) -> usize {
        let index = self.queries.len();
        self.queries.push((l, d, r, u));
        index
    }

    /// Results in query order. The total number of rectangle and query endpoints
    /// on one axis must fit in u32.
    /// In integer rings, sums of weight times both absolute coordinates must fit in R::T.
    pub fn execute(self) -> Vec<R::T>
    where
        R: Ring<Additive: Invertible>,
        R::T: From<T>,
        T: RadixSortKey,
    {
        let n = self.rectangles.len();
        let q = self.queries.len();
        assert!(n + q <= u32::MAX as usize / 2);
        let mut endpoints: Vec<_> = self
            .rectangles
            .iter()
            .flat_map(|&(_, d, _, u, _)| [d, u])
            .chain(self.queries.iter().flat_map(|&(_, d, _, u)| [d, u]))
            .enumerate()
            .map(|(i, y)| (y, i as u32))
            .collect();
        endpoints.radix_sort_by_key(|&(y, _)| y);
        let mut positions = vec![0u32; endpoints.len()];
        let mut len = 0;
        let mut previous = None;
        for (y, id) in endpoints {
            // Stable sorting puts updates before queries at equal y. Including an
            // update exactly on a query boundary contributes zero height.
            let update = (id as usize) < 2 * n;
            len += u32::from(update && previous != Some(y));
            positions[id as usize] = len - u32::from(update);
            previous = Some(y);
        }
        let (updates, queries) = positions.as_chunks().0.split_at(n);
        let mut points: Vec<_> = self
            .rectangles
            .iter()
            .enumerate()
            .flat_map(|(i, &(l, _, r, _, _))| [(l, 2 * i as u32), (r, 2 * i as u32 + 1)])
            .collect();
        points.radix_sort_by_key(|&(x, _)| x);
        let mut events: Vec<_> = self
            .queries
            .iter()
            .enumerate()
            .flat_map(|(i, &(l, _, r, _))| [(l, 2 * i as u32), (r, 2 * i as u32 + 1)])
            .collect();
        events.radix_sort_by_key(|&(x, _)| x);
        let mut bit = BinaryIndexedTree::<ArrayOperation<R::Additive, 4>>::new(len as usize);
        let mut ahead = points.iter().skip(8);
        let mut points = points.iter().copied().peekable();
        let mut answers = vec![R::zero(); q];
        for (j, &(x, id)) in events.iter().enumerate() {
            if let Some(&(_, next)) = events.get(j + 8) {
                let i = next as usize / 2;
                prefetch_block(&self.queries[i]);
                prefetch_block(&queries[i]);
            }
            while points.peek().is_some_and(|&(px, _)| px < x) {
                if let Some(&(_, next)) = ahead.next() {
                    let i = next as usize / 2;
                    prefetch_block(&self.rectangles[i]);
                    prefetch_block(&updates[i]);
                }
                let (px, edge) = points.next().unwrap();
                let i = edge as usize / 2;
                let (_, d, _, u, ref w) = self.rectangles[i];
                let [di, ui] = updates[i];
                // Swapping the lower and upper sides negates the weight on the right side.
                let (di, ui, d, u) = if edge % 2 == 0 {
                    (di, ui, d, u)
                } else {
                    (ui, di, u, d)
                };
                let wx = R::mul(w, &px.into());
                let wd = R::mul(w, &d.into());
                let wxd = R::mul(&wx, &d.into());
                bit.update(di as usize, [w.clone(), wx.clone(), wd, wxd]);
                let w = R::neg(w);
                let wx = R::neg(&wx);
                let wu = R::mul(&w, &u.into());
                let wxu = R::mul(&wx, &u.into());
                bit.update(ui as usize, [w, wx, wu, wxu]);
            }
            let i = id as usize / 2;
            let (_, d, _, u) = self.queries[i];
            let [di, ui] = queries[i];
            let (minus, plus) = if id % 2 == 0 {
                ((u, ui), (d, di))
            } else {
                ((d, di), (u, ui))
            };
            for ((y, yi), add) in [(minus, false), (plus, true)] {
                let [w, wx, wy, wxy] = bit.accumulate0(yi as usize);
                let value = R::add(
                    &R::sub(
                        &R::mul(&R::sub(&R::mul(&w, &x.into()), &wx), &y.into()),
                        &R::mul(&wy, &x.into()),
                    ),
                    &wxy,
                );
                if add {
                    R::add_assign(&mut answers[i], &value);
                } else {
                    R::sub_assign(&mut answers[i], &value);
                }
            }
        }
        answers
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AddMulOperation, num::mint_basic::MInt998244353 as M,
        tools::testutil::exhaustive_sequences,
    };

    #[test]
    fn test_static_rectangle_add_rectangle_sum() {
        let rectangles: Vec<_> = (0..=2u32)
            .flat_map(|l| {
                (l..=2).flat_map(move |r| {
                    (0..=2u32).flat_map(move |d| (d..=2).map(move |u| (l, d, r, u)))
                })
            })
            .collect();
        let weighted: Vec<_> = rectangles
            .iter()
            .flat_map(|&(l, d, r, u)| (-1..=1i64).map(move |w| (l, d, r, u, w)))
            .collect();
        let boundaries = crate::tools::testutil::integer_cases(i64::MIN..=i64::MAX)
            .map(|weight| vec![(0, 0, u32::MAX, u32::MAX, weight)]);
        let queries: Vec<_> = rectangles
            .iter()
            .copied()
            .chain([(0, 0, u32::MAX, u32::MAX)])
            .collect();
        for input in exhaustive_sequences(weighted.iter().copied(), 0..=2).chain(boundaries) {
            let expected: Vec<i128> = queries
                .iter()
                .map(|&(l, d, r, u)| {
                    input
                        .iter()
                        .map(|&(ll, dd, rr, uu, w)| {
                            r.min(rr).saturating_sub(l.max(ll)) as i128
                                * u.min(uu).saturating_sub(d.max(dd)) as i128
                                * w as i128
                        })
                        .sum()
                })
                .collect();
            let mut integer = StaticRectangleAddRectangleSum::<_, AddMulOperation<i128>>::new(
                input.iter().map(|&(l, d, r, u, w)| (l, d, r, u, w as i128)),
            );
            let mut modular = StaticRectangleAddRectangleSum::<_, AddMulOperation<M>>::new(
                input
                    .iter()
                    .map(|&(l, d, r, u, w)| (l, d, r, u, M::from(w))),
            );
            for (index, &(l, d, r, u)) in queries.iter().enumerate() {
                assert_eq!(integer.query(l, d, r, u), index);
                assert_eq!(modular.query(l, d, r, u), index);
            }
            assert_eq!(integer.execute(), expected);
            assert_eq!(
                modular.execute(),
                expected.into_iter().map(M::from).collect::<Vec<_>>()
            );
        }
        assert!(
            StaticRectangleAddRectangleSum::<_, AddMulOperation<i128>>::new(
                weighted
                    .into_iter()
                    .map(|(l, d, r, u, w)| (l, d, r, u, w as i128)),
            )
            .execute()
            .is_empty()
        );
    }
}
