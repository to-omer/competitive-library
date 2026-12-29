use super::Zero;
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    ops::{Add, AddAssign, Sub},
};

/// Unit-weight breakpoints with O(log n) additions and O(1) minimum.
/// Use `WeightedSlopeTrick` for arbitrary weights or repeated point queries.
#[derive(Debug, Clone)]
pub struct SlopeTrick<T = i64> {
    left: BinaryHeap<T>,
    right: BinaryHeap<Reverse<T>>,
    addl: T,
    addr: T,
    minval: T,
}

impl<T> Default for SlopeTrick<T>
where
    T: Ord + Zero,
{
    fn default() -> Self {
        Self {
            left: BinaryHeap::new(),
            right: BinaryHeap::new(),
            addl: T::zero(),
            addr: T::zero(),
            minval: T::zero(),
        }
    }
}

impl<T> SlopeTrick<T>
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T> + AddAssign,
{
    pub fn new() -> Self {
        Self::default()
    }
    /// f(x) = n |x - a|
    pub fn valley(a: T, n: usize) -> Self {
        Self {
            left: BinaryHeap::from(vec![a; n]),
            right: BinaryHeap::from(vec![Reverse(a); n]),
            ..Self::new()
        }
    }
    pub fn minimum(&self) -> T {
        self.minval
    }
    /// The closed interval of minimizers, with None for an unbounded endpoint.
    pub fn min_range(&self) -> (Option<T>, Option<T>) {
        (
            self.left.peek().map(|&x| x + self.addl),
            self.right.peek().map(|x| x.0 + self.addr),
        )
    }
    pub fn add_const(&mut self, a: T) {
        self.minval += a;
    }
    /// f(x) += max(0, x - a)
    pub fn add_ramp(&mut self, a: T) {
        let mut x = a;
        if let Some(mut top) = self.left.peek_mut()
            && *top + self.addl > a
        {
            x = *top + self.addl;
            self.minval += x - a;
            *top = a - self.addl;
        }
        self.right.push(Reverse(x - self.addr));
    }
    /// f(x) += max(0, a - x)
    pub fn add_pmar(&mut self, a: T) {
        let mut x = a;
        if let Some(mut top) = self.right.peek_mut()
            && top.0 + self.addr < a
        {
            x = top.0 + self.addr;
            self.minval += a - x;
            *top = Reverse(a - self.addr);
        }
        self.left.push(x - self.addl);
    }
    /// f(x) += |x - a|
    pub fn add_abs(&mut self, a: T) {
        self.add_ramp(a);
        self.add_pmar(a);
    }
    /// f'(x) = min f(y) for y >= x
    pub fn clear_left(&mut self) {
        self.left.clear();
        self.addl = T::zero();
    }
    /// f'(x) = min f(y) for y <= x
    pub fn clear_right(&mut self) {
        self.right.clear();
        self.addr = T::zero();
    }
    /// f'(x) = f(x - a)
    pub fn shift(&mut self, a: T) {
        self.slide_minimum(a, a);
    }
    /// f'(x) = min f(y) for x - b <= y <= x - a
    pub fn slide_minimum(&mut self, a: T, b: T) {
        assert!(a <= b);
        self.addl += a;
        self.addr += b;
    }
    /// f(x) in O(n).
    pub fn eval(&self, x: T) -> T {
        let mut value = self.minval;
        for &a in &self.left {
            let y = a + self.addl;
            if y > x {
                value += y - x;
            }
        }
        for &Reverse(a) in &self.right {
            let y = a + self.addr;
            if y < x {
                value += x - y;
            }
        }
        value
    }
    /// Adds another function in O(min(n, m) log(n + m)).
    pub fn merge(&mut self, mut other: Self) {
        if self.left.len() + self.right.len() < other.left.len() + other.right.len() {
            std::mem::swap(self, &mut other);
        }
        self.minval += other.minval;
        for a in other.left {
            self.add_pmar(a + other.addl);
        }
        for Reverse(a) in other.right {
            self.add_ramp(a + other.addr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn slope_trick() {
        let mut rng = Xorshift::default();
        for i in 0..640 {
            let a = rng.random(-8i64..=8);
            let mut f = SlopeTrick::valley(a, i % 5);
            let mut values = (-32i64..=32)
                .map(|x| (x - a).abs() * (i % 5) as i64)
                .collect::<Vec<_>>();
            for j in 0..32 {
                let m = *values.iter().min().unwrap();
                let lo = values.iter().position(|&x| x == m).unwrap();
                let hi = values.iter().rposition(|&x| x == m).unwrap();
                assert_eq!(f.minimum(), m);
                assert_eq!(
                    f.min_range(),
                    (
                        (lo > 0).then_some(lo as i64 - 32),
                        (hi < 64).then_some(hi as i64 - 32)
                    )
                );
                for (x, &v) in (-32..=32).zip(&values) {
                    assert_eq!(f.eval(x), v);
                }
                let a = rng.random(-8..=8);
                match (i + j) % 8 {
                    0 => {
                        f.add_abs(a);
                        for (x, y) in (-32..=32).zip(&mut values) {
                            *y += (x - a).abs();
                        }
                    }
                    1 => {
                        f.add_ramp(a);
                        for (x, y) in (-32..=32).zip(&mut values) {
                            *y += (x - a).max(0);
                        }
                    }
                    2 => {
                        f.add_pmar(a);
                        for (x, y) in (-32..=32).zip(&mut values) {
                            *y += (a - x).max(0);
                        }
                    }
                    3 => {
                        f.slide_minimum(-1, 1);
                        let old = values.clone();
                        for (k, v) in values.iter_mut().enumerate() {
                            *v = *old[k.saturating_sub(1)..=(k + 1).min(64)]
                                .iter()
                                .min()
                                .unwrap();
                        }
                    }
                    4 => {
                        f.clear_left();
                        for k in (0..64).rev() {
                            values[k] = values[k].min(values[k + 1]);
                        }
                    }
                    5 => {
                        f.clear_right();
                        for k in 1..65 {
                            values[k] = values[k].min(values[k - 1]);
                        }
                    }
                    _ => {
                        let mut g = SlopeTrick::valley(a, j);
                        g.shift(2);
                        g.add_const(a);
                        f.merge(g);
                        for (x, y) in (-32..=32).zip(&mut values) {
                            *y += (x - a - 2).abs() * j as i64 + a;
                        }
                    }
                }
            }
        }
    }
}
