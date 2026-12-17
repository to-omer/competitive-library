use super::{Complex, Containment, Zero};
use std::{
    collections::BTreeSet,
    ops::{Add, Mul, Sub},
};

/// Strict convex hull with amortized logarithmic insertion and logarithmic location.
pub struct IncrementalConvexHull<T> {
    chains: [BTreeSet<Complex<T>>; 2],
    area: T,
}

impl<T> Default for IncrementalConvexHull<T>
where
    T: Zero,
{
    fn default() -> Self {
        Self {
            chains: Default::default(),
            area: T::zero(),
        }
    }
}

impl<T> IncrementalConvexHull<T>
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    pub fn twice_area(&self) -> T {
        self.area
    }

    pub fn locate(&self, p: Complex<T>) -> Containment {
        let a = Self::side(&self.chains[0], p, false);
        let b = Self::side(&self.chains[1], p, true);
        if a == Containment::Outside || b == Containment::Outside {
            Containment::Outside
        } else if a == Containment::Boundary || b == Containment::Boundary {
            Containment::Boundary
        } else {
            Containment::Inside
        }
    }

    pub fn insert(&mut self, p: Complex<T>) {
        for (i, chain) in self.chains.iter_mut().enumerate() {
            let upper = i == 1;
            if Self::side(chain, p, upper) != Containment::Outside {
                continue;
            }
            let cross = |a: Complex<T>, b: Complex<T>| if upper { b.cross(a) } else { a.cross(b) };
            // Each removed edge adds the triangle with apex p. The two chains'
            // contributions at an old extreme cancel when p extends the x range.
            let mut left = chain.range(..p).next_back().copied();
            let mut right = chain.range(p..).next().copied();
            if let (Some(a), Some(b)) = (left, right) {
                self.area = self.area + cross(b - p, a - p);
            }
            while let Some(b) = left {
                let Some(&a) = chain.range(..b).next_back() else {
                    break;
                };
                if cross(b - a, p - a) > T::zero() {
                    break;
                }
                self.area = self.area + cross(b - p, a - p);
                chain.remove(&b);
                left = Some(a);
            }
            while let Some(b) = right {
                let Some(&c) = chain.range(b..).nth(1) else {
                    break;
                };
                if cross(b - p, c - p) > T::zero() {
                    break;
                }
                self.area = self.area + cross(c - p, b - p);
                chain.remove(&b);
                right = Some(c);
            }
            chain.insert(p);
        }
    }

    fn side(chain: &BTreeSet<Complex<T>>, p: Complex<T>, upper: bool) -> Containment {
        let Some(&b) = chain.range(p..).next() else {
            return Containment::Outside;
        };
        if p == b {
            return Containment::Boundary;
        }
        let Some(&a) = chain.range(..p).next_back() else {
            return Containment::Outside;
        };
        let d = (b - a).cross(p - a);
        if d == T::zero() {
            Containment::Boundary
        } else if (d < T::zero()) == upper {
            Containment::Inside
        } else {
            Containment::Outside
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geometry::ConvexHull, tools::Xorshift};

    #[test]
    fn test_insert() {
        for m in crate::tools::testutil::integer_cases(1..=1_000_000_000i64) {
            let mut hull = IncrementalConvexHull::default();
            for (x, y) in [(m, m), (1 - m, m), (m, 1 - m), (1 - m, 1 - m), (-m, m)] {
                hull.insert(Complex::new(x, y));
            }
            let side = 2 * m - 1;
            assert_eq!(hull.twice_area(), side * (2 * side + 1));
        }
        let mut rng = Xorshift::default();
        for n in 0..=64 {
            let mut ps = Vec::new();
            let mut hull = IncrementalConvexHull::default();
            for _ in 0..n {
                let p = Complex::new(rng.rand(11) as i64 - 5, rng.rand(11) as i64 - 5);
                ps.push(p);
                hull.insert(p);
                let v = ConvexHull::from_points(ps.clone()).into_vec();
                let edges = || v.iter().zip(v.iter().cycle().skip(1));
                assert_eq!(hull.twice_area(), edges().map(|(&a, &b)| a.cross(b)).sum());
                for x in -5..=5 {
                    for y in -5..=5 {
                        let p = Complex::new(x, y);
                        let expected = if edges()
                            .any(|(&a, &b)| (a - p).cross(b - p) == 0 && (a - p).dot(b - p) <= 0)
                        {
                            Containment::Boundary
                        } else if edges().all(|(&a, &b)| (a - p).cross(b - p) > 0) {
                            Containment::Inside
                        } else {
                            Containment::Outside
                        };
                        assert_eq!(hull.locate(p), expected);
                    }
                }
            }
        }
    }
}
