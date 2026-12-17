use std::ops::Range;

pub struct Static2DTree<T, U, V>
where
    T: Ord,
    U: Ord,
{
    data: Vec<(T, U, V)>,
}

impl<T, U, V> Static2DTree<T, U, V>
where
    T: Ord,
    U: Ord,
{
    pub fn new<I>(data: I) -> Self
    where
        I: IntoIterator<Item = (T, U, V)>,
    {
        let mut data: Vec<_> = data.into_iter().collect();
        let n = data.len();
        Self::build(&mut data, 0, n, 0);
        Self { data }
    }
    fn build(data: &mut [(T, U, V)], l: usize, r: usize, depth: usize) {
        if r - l <= 1 {
            return;
        }
        let m = l.midpoint(r);
        if depth.is_multiple_of(2) {
            data[l..r].select_nth_unstable_by(m - l, |p, q| p.0.cmp(&q.0));
        } else {
            data[l..r].select_nth_unstable_by(m - l, |p, q| p.1.cmp(&q.1));
        }
        Self::build(data, l, m, depth + 1);
        Self::build(data, m + 1, r, depth + 1);
    }
    /// Returns the values in the half-open rectangle. Their order is unspecified.
    pub fn range(&self, range1: Range<T>, range2: Range<U>) -> Vec<&V> {
        let mut res = vec![];
        self.range_inner(&range1, &range2, 0, self.data.len(), 0, &mut res);
        res
    }
    fn range_inner<'a>(
        &'a self,
        range1: &Range<T>,
        range2: &Range<U>,
        l: usize,
        r: usize,
        depth: usize,
        res: &mut Vec<&'a V>,
    ) {
        if l < r {
            let m = l.midpoint(r);
            let (t, u, v) = &self.data[m];
            if range1.contains(t) && range2.contains(u) {
                res.push(v);
            }
            if if depth.is_multiple_of(2) {
                &range1.start <= t
            } else {
                &range2.start <= u
            } {
                self.range_inner(range1, range2, l, m, depth + 1, res);
            }
            if if depth.is_multiple_of(2) {
                t < &range1.end
            } else {
                u < &range2.end
            } {
                self.range_inner(range1, range2, m + 1, r, depth + 1, res);
            }
        }
    }
}

impl<T, V> Static2DTree<T, T, V>
where
    T: Copy
        + Ord
        + std::ops::Sub<Output = T>
        + std::ops::Add<Output = T>
        + std::ops::Mul<Output = T>,
{
    /// Returns a value and its squared Euclidean distance.
    pub fn nearest_neighbor(&self, x: T, y: T) -> Option<(&V, T)> {
        let mut best = None;
        Self::nearest(&self.data, x, y, false, &mut best);
        best
    }
    fn nearest<'a>(
        data: &'a [(T, T, V)],
        x: T,
        y: T,
        vertical: bool,
        best: &mut Option<(&'a V, T)>,
    ) {
        if data.is_empty() {
            return;
        }
        let (l, r) = data.split_at(data.len() / 2);
        let (a, b, v) = &r[0];
        let (dx, dy) = (x.max(*a) - x.min(*a), y.max(*b) - y.min(*b));
        let dist = dx * dx + dy * dy;
        if best.is_none_or(|(_, d)| dist < d) {
            *best = Some((v, dist));
        }
        let (left, delta) = if vertical { (y < *b, dy) } else { (x < *a, dx) };
        let (near, far) = if left { (l, &r[1..]) } else { (&r[1..], l) };
        Self::nearest(near, x, y, !vertical, best);
        if delta * delta < best.unwrap().1 {
            Self::nearest(far, x, y, !vertical, best);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_static_2d_tree() {
        let mut rng = Xorshift::default();
        for len in crate::tools::testutil::integer_cases(0..=300usize)
            .chain([31, 32, 33, 63, 64, 65, 127, 128, 129, 255, 256, 257])
        {
            let radius = rng.rand(64) as i32 + 1;
            let values: Vec<_> = (0..len)
                .map(|index| {
                    (
                        rng.rand((radius * 2 + 1) as u64) as i32 - radius,
                        rng.rand((radius * 2 + 1) as u64) as i32 - radius,
                        index,
                    )
                })
                .collect();
            let tree = Static2DTree::new(values.iter().copied());
            for _ in 0..200 {
                let mut x = [
                    rng.rand((radius * 2 + 3) as u64) as i32 - radius - 1,
                    rng.rand((radius * 2 + 3) as u64) as i32 - radius - 1,
                ];
                let mut y = [
                    rng.rand((radius * 2 + 3) as u64) as i32 - radius - 1,
                    rng.rand((radius * 2 + 3) as u64) as i32 - radius - 1,
                ];
                let distance = |i: usize| (values[i].0 - x[0]).pow(2) + (values[i].1 - y[0]).pow(2);
                let nearest = tree.nearest_neighbor(x[0], y[0]);
                assert_eq!(
                    nearest.map(|(&i, d)| {
                        assert_eq!(d, distance(i));
                        d
                    }),
                    (0..len).map(distance).min()
                );
                x.sort_unstable();
                y.sort_unstable();

                let mut actual: Vec<_> = tree
                    .range(x[0]..x[1], y[0]..y[1])
                    .into_iter()
                    .copied()
                    .collect();
                let mut expected: Vec<_> = values
                    .iter()
                    .filter(|(px, py, _)| x[0] <= *px && *px < x[1] && y[0] <= *py && *py < y[1])
                    .map(|(_, _, value)| *value)
                    .collect();
                actual.sort_unstable();
                expected.sort_unstable();
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn nearest_at_limits() {
        for ps in crate::tools::testutil::point_sets() {
            let tree = Static2DTree::new(ps.iter().enumerate().map(|(i, p)| (p.re, p.im, i)));
            for x in 0..=20 {
                for y in 0..=20 {
                    let (x, y) = (i16::MIN + x, i16::MAX - y);
                    let dist = |i: usize| {
                        (i128::from(x) - i128::from(ps[i].re)).pow(2)
                            + (i128::from(y) - i128::from(ps[i].im)).pow(2)
                    };
                    assert_eq!(
                        tree.nearest_neighbor(x, y).map(|(&i, d)| {
                            assert_eq!(i128::from(d), dist(i));
                            dist(i)
                        }),
                        (0..ps.len()).map(dist).min()
                    );
                }
            }
        }
    }
}
