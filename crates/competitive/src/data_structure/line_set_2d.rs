use super::Zero;
use std::{
    cmp::Ordering,
    ops::{Add, Mul, Sub},
};

/// Dynamic extrema of ax + by over inserted points. Products of coordinate
/// differences and dot products must fit in T. For the area of the convex hull
/// or point location, use `IncrementalConvexHull`.
#[derive(Clone, Debug)]
pub struct LineSet2D<T> {
    lower: Hull<T>,
    upper: Hull<T>,
}

impl<T> Default for LineSet2D<T> {
    fn default() -> Self {
        Self {
            lower: Hull(Vec::new()),
            upper: Hull(Vec::new()),
        }
    }
}

impl<T> LineSet2D<T>
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, x: T, y: T) {
        self.lower.insert((x, y), Ordering::Less);
        self.upper.insert((x, y), Ordering::Greater);
    }

    pub fn query_max(&self, a: T, b: T) -> Option<T> {
        let hull = if b < T::zero() {
            &self.lower
        } else {
            &self.upper
        };
        hull.extreme(a, b, Ordering::Less)
    }

    pub fn query_min(&self, a: T, b: T) -> Option<T> {
        let hull = if b < T::zero() {
            &self.upper
        } else {
            &self.lower
        };
        hull.extreme(a, b, Ordering::Greater)
    }
}

#[derive(Clone, Debug)]
struct Hull<T>(Vec<Vec<(T, T)>>);

impl<T> Hull<T>
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    fn extreme(&self, a: T, b: T, order: Ordering) -> Option<T> {
        let dot = |(x, y): (T, T)| a * x + b * y;
        let mut blocks = self.0.as_slice();
        while blocks.len() > 1 {
            let (l, r) = blocks.split_at(blocks.len() / 2);
            blocks = if dot(*l.last().unwrap().last().unwrap()).cmp(&dot(r[0][0])) == order {
                r
            } else {
                l
            };
        }
        let mut points = blocks.first()?.as_slice();
        while points.len() > 1 {
            let (l, r) = points.split_at(points.len() / 2);
            points = if dot(l[l.len() - 1]).cmp(&dot(r[0])) == order {
                r
            } else {
                l
            };
        }
        Some(dot(points[0]))
    }

    fn insert(&mut self, p: (T, T), order: Ordering) {
        const BLOCK: usize = 128;
        if self.0.is_empty() {
            self.0.push(vec![p]);
            return;
        }
        let bend = |(x, y): (T, T), (u, v): (T, T), (a, b): (T, T)| {
            let lhs = (v - y) * (a - u);
            let rhs = (b - v) * (u - x);
            lhs.cmp(&rhs) == order
        };
        let mut k = self
            .0
            .partition_point(|block| block.last().unwrap().0 < p.0)
            .min(self.0.len() - 1);
        let mut i = self.0[k].partition_point(|q| q.0 < p.0);
        if let Some(&q) = self.0[k].get(i)
            && q.0 == p.0
        {
            if p.1.cmp(&q.1) != order {
                return;
            }
            self.0[k][i] = p;
        } else {
            if let Some((j, h)) = self.prev(k, i)
                && let Some(&q) = self.0[k].get(i)
                && !bend(self.0[j][h], p, q)
            {
                return;
            }
            self.0[k].insert(i, p);
        }
        while let Some((j, h)) = self.prev(k, i)
            && let Some((l, g)) = self.prev(j, h)
        {
            if bend(self.0[l][g], self.0[j][h], p) {
                break;
            }
            self.0[j].remove(h);
            if j == k {
                i -= 1;
            } else if self.0[j].is_empty() {
                self.0.remove(j);
                k -= 1;
            }
        }
        while let Some((j, h)) = self.next(k, i)
            && let Some((l, g)) = self.next(j, h)
        {
            if bend(p, self.0[j][h], self.0[l][g]) {
                break;
            }
            self.0[j].remove(h);
            if self.0[j].is_empty() {
                self.0.remove(j);
            }
        }
        if self.0[k].len() == BLOCK {
            let tail = self.0[k].split_off(BLOCK / 2);
            self.0.insert(k + 1, tail);
        }
    }

    fn prev(&self, k: usize, i: usize) -> Option<(usize, usize)> {
        if i > 0 {
            Some((k, i - 1))
        } else if k > 0 {
            Some((k - 1, self.0[k - 1].len() - 1))
        } else {
            None
        }
    }

    fn next(&self, k: usize, i: usize) -> Option<(usize, usize)> {
        if i + 1 < self.0[k].len() {
            Some((k, i + 1))
        } else if k + 1 < self.0.len() {
            Some((k + 1, 0))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_dot_product_extrema() {
        let mut rng = Xorshift::default();
        for sign in [1, -1] {
            let mut hull = LineSet2D::new();
            assert_eq!(hull.query_max(0, 1), None);
            let mut points = Vec::new();
            let mut xs: Vec<_> = (-512..=512i64).collect();
            rng.shuffle(&mut xs);
            // The later points lie outside the parabola and remove ever longer runs.
            let outside: Vec<_> = (1..=256).map(|i| (rng.random(-512..=512), i)).collect();
            for (x, i) in xs.into_iter().map(|x| (x, 0)).chain(outside) {
                let y = sign * (x * x - i * i);
                for y in [y, y + sign, y] {
                    hull.insert(x, y);
                    points.push((x, y));
                }
                let a = rng.random(-1050..=1050);
                for (a, b) in [(a, 1), (a, -1), (a, 0), (0, 0)] {
                    let dots = || points.iter().map(|&(x, y)| a * x + b * y);
                    assert_eq!(hull.query_max(a, b), dots().max());
                    assert_eq!(hull.query_min(a, b), dots().min());
                }
            }
        }
    }
}
