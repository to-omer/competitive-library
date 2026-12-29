use super::{
    AdditiveOperation, ImplicitAvlTree, IteratorExt, LazyMapMonoid, LazyMapMonoidWithKeyAct,
    MapAgg, MapMonoid, MaxOperation, ReversibleMapMonoid, Signed,
};
use std::marker::PhantomData;

/// Convex piecewise-linear function with nonnegative breakpoint weights.
/// Additions, sliding minima and point queries take O(log n), independent of the weights.
/// Use `SlopeTrick` for unit weights and constant-time minima.
/// Total weight, weighted coordinate sums and intermediate values must fit in T.
pub struct WeightedSlopeTrick<T = i64>
where
    T: Signed,
{
    // f(x) = intercept - left * x + sum w * max(0, x - p).
    points: ImplicitAvlTree<Breakpoints<T>, 64>,
    left: T,
    intercept: T,
}

impl<T> Default for WeightedSlopeTrick<T>
where
    T: Signed,
{
    fn default() -> Self {
        Self {
            points: ImplicitAvlTree::new(),
            left: T::zero(),
            intercept: T::zero(),
        }
    }
}

impl<T> WeightedSlopeTrick<T>
where
    T: Signed,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn minimum(&mut self) -> T {
        let (i, rest, sum) = self.boundary();
        let mut value = self.intercept - sum;
        if rest > T::zero() {
            value -= self.points.get(i).unwrap().0 * rest;
        }
        value
    }

    /// The closed interval of minimizers, with None for an unbounded endpoint.
    pub fn min_range(&mut self) -> (Option<T>, Option<T>) {
        let (i, rest, _) = self.boundary();
        let upper = self.points.get(i).map(|p| p.0);
        let lower = if rest > T::zero() {
            upper
        } else {
            i.checked_sub(1).map(|j| self.points.get(j).unwrap().0)
        };
        (lower, upper)
    }

    pub fn eval(&mut self, x: T) -> T {
        let (_, weight, sum) = self.prefix(|p| p.0 < x);
        self.intercept - sum + (weight - self.left) * x
    }

    pub fn add_const(&mut self, a: T) {
        self.intercept += a;
    }

    /// f(x) += c max(0, x - a)
    pub fn add_ramp(&mut self, a: T, c: T) {
        self.insert(a, c);
    }

    /// f(x) += c max(0, a - x)
    pub fn add_pmar(&mut self, a: T, c: T) {
        self.insert(a, c);
        self.left += c;
        self.intercept += a * c;
    }

    /// f(x) += c |x - a|
    pub fn add_abs(&mut self, a: T, c: T) {
        self.insert(a, c + c);
        self.left += c;
        self.intercept += a * c;
    }

    /// Adds another function in O(min(n + m, min(n, m) log(n + m))).
    pub fn merge(&mut self, mut other: Self) {
        if self.points.len() < other.points.len() {
            std::mem::swap(self, &mut other);
        }
        self.left += other.left;
        self.intercept += other.intercept;
        let n = self.points.len();
        if n > 1 && other.points.len() as u64 * n.ilog2() as u64 >= 2 * n as u64 {
            self.points = self
                .points
                .iter()
                .copied()
                .merge_by(other.points.iter().copied(), |x, y| x.0 <= y.0)
                .collect();
        } else {
            for &(x, w) in other.points.iter() {
                self.insert(x, w);
            }
        }
    }

    /// f'(x) = min f(y) for y >= x. Removes k breakpoints in O((k + 1) log n).
    pub fn clear_left(&mut self) {
        let i = self.split_minimum();
        self.intercept -= self.points.fold(..i).2;
        self.left = T::zero();
        for _ in 0..i {
            self.points.remove(0);
        }
    }

    /// f'(x) = min f(y) for y <= x. Removes k breakpoints in O((k + 1) log n).
    pub fn clear_right(&mut self) {
        let i = self.split_minimum();
        while self.points.len() > i {
            self.points.pop();
        }
    }

    pub fn shift(&mut self, a: T) {
        self.points.update(.., a);
        self.intercept += self.left * a;
    }

    /// f'(x) = min f(y) for x - b <= y <= x - a
    pub fn slide_minimum(&mut self, a: T, b: T) {
        assert!(a <= b);
        let i = self.split_minimum();
        self.points.update(..i, a);
        self.points.update(i.., b);
        self.intercept += self.left * a;
    }

    fn insert(&mut self, x: T, w: T) {
        assert!(w >= T::zero());
        if !w.is_zero() {
            let i = self.points.partition_point_acc(0, |p| p.0 < x);
            self.points.insert(i, (x, w));
        }
    }

    fn prefix(&mut self, pred: impl Fn(&(T, T, T)) -> bool) -> (usize, T, T) {
        // Accepted prefixes grow in traversal order. Keep the last fold to avoid a second search.
        let mut prefix = (T::zero(), T::zero());
        let i = self.points.partition_point_acc(0, |p| {
            if !pred(p) {
                return false;
            }
            prefix = (p.1, p.2);
            true
        });
        (i, prefix.0, prefix.1)
    }

    fn boundary(&mut self) -> (usize, T, T) {
        let left = self.left;
        let (i, weight, sum) = self.prefix(|p| p.1 <= left);
        (i, self.left - weight, sum)
    }

    fn split_minimum(&mut self) -> usize {
        let (i, weight, _) = self.boundary();
        if weight.is_zero() {
            return i;
        }
        // A breakpoint straddling slope zero moves in both directions.
        let x = self.points.get(i).unwrap().0;
        self.points.modify(i, |&(_, w)| (x, w - weight));
        self.points.insert(i, (x, weight));
        i + 1
    }
}

struct Breakpoints<T>(PhantomData<fn() -> T>);

impl<T> MapMonoid for Breakpoints<T>
where
    T: Signed,
{
    type Key = (T, T);
    type AggMonoid = (MaxOperation<T>, AdditiveOperation<T>, AdditiveOperation<T>);
    fn single_agg(&(x, w): &Self::Key) -> MapAgg<Self> {
        (x, w, x * w)
    }
}

impl<T> ReversibleMapMonoid for Breakpoints<T>
where
    T: Signed,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}

impl<T> LazyMapMonoid for Breakpoints<T>
where
    T: Signed,
{
    type ActMonoid = AdditiveOperation<T>;
    fn act_agg(&(x, w, s): &MapAgg<Self>, &a: &T) -> Option<MapAgg<Self>> {
        Some((if w.is_zero() { x } else { x + a }, w, s + a * w))
    }
}

impl<T> LazyMapMonoidWithKeyAct for Breakpoints<T>
where
    T: Signed,
{
    fn act_key(&(x, w): &Self::Key, &a: &T) -> Self::Key {
        (x + a, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn weighted_slope_trick() {
        let mut rng = Xorshift::default();
        for i in 0..64 {
            let mut f = WeightedSlopeTrick::new();
            let mut values = vec![0i128; 129];
            for j in 0..512 {
                let x = rng.random(-8i128..=8);
                let w = match j % 16 {
                    0 => 0,
                    1 => 1i128 << 80,
                    _ => rng.random(1..=100),
                };
                let op = if j < 256 { j % 3 } else { rng.random(0..8) };
                match op {
                    0 => f.add_ramp(x, w),
                    1 => f.add_pmar(x, w),
                    2 => f.add_abs(x, w),
                    3 => {
                        let mut g = WeightedSlopeTrick::new();
                        if j % 2 == 0 {
                            g.add_abs(x, w);
                        } else {
                            for _ in 0..32 {
                                g.add_abs(x, w / 32);
                            }
                            g.add_abs(x, w % 32);
                        }
                        g.shift(1);
                        g.add_const(x);
                        if i % 2 == 0 {
                            std::mem::swap(&mut f, &mut g);
                        }
                        f.merge(g);
                    }
                    4 => {
                        f.clear_left();
                        for k in (0..128).rev() {
                            values[k] = values[k].min(values[k + 1]);
                        }
                    }
                    5 => {
                        f.clear_right();
                        for k in 1..=128 {
                            values[k] = values[k].min(values[k - 1]);
                        }
                    }
                    _ => {
                        f.slide_minimum(-1, 1);
                        let old = values.clone();
                        for (k, v) in values.iter_mut().enumerate() {
                            *v = *old[k.saturating_sub(1)..=(k + 1).min(128)]
                                .iter()
                                .min()
                                .unwrap();
                        }
                    }
                }
                if op < 4 {
                    for (k, v) in values.iter_mut().enumerate() {
                        let d = k as i128 - 64 - x;
                        *v += match op {
                            0 => w * d.max(0),
                            1 => w * (-d).max(0),
                            2 => w * d.abs(),
                            _ => w * (d - 1).abs() + x,
                        };
                    }
                }
                let k = rng.random(0..values.len());
                assert_eq!(f.eval(k as i128 - 64), values[k]);
                let min = *values.iter().min().unwrap();
                assert_eq!(f.minimum(), min);
                let (l, r) = f.min_range();
                assert_eq!(
                    l.unwrap_or(-64).max(-64) + 64,
                    values.iter().position(|&v| v == min).unwrap() as i128
                );
                assert_eq!(
                    r.unwrap_or(64).min(64) + 64,
                    values.iter().rposition(|&v| v == min).unwrap() as i128
                );
            }
        }
    }
}
