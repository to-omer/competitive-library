use super::{ApproxOrd, TotalOrd, Zero};
use std::{
    collections::BTreeMap,
    ops::{Add, Mul, Sub},
};

pub fn interval_union_length<T>(intervals: &mut [(T, T)]) -> T
where
    T: Copy + PartialOrd + Zero + Add<Output = T> + Sub<Output = T>,
{
    intervals.sort_unstable_by_key(|&(l, _)| TotalOrd(l));
    let mut sum = T::zero();
    let Some(&(mut right, _)) = intervals.first() else {
        return sum;
    };
    for &(l, r) in intervals.iter() {
        if right < l {
            right = l;
        }
        if right < r {
            sum = sum + (r - right);
            right = r;
        }
    }
    sum
}

/// Allows rotation and contact with the boundary.
/// For integers, products of four side lengths and their sums must fit in T.
pub fn rectangle_fits<T>(inner: (T, T), outer: (T, T)) -> bool
where
    T: Copy + ApproxOrd + PartialOrd + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    let order = |(a, b)| if a < b { (b, a) } else { (a, b) };
    let (a, b) = order(inner);
    let (x, y) = order(outer);
    let fits = |a: T, b: T| a <= b || a.approx_cmp(&b).is_le();
    if !fits(b, y) {
        return false;
    }
    if fits(a, x) {
        return true;
    }
    // At simultaneous contact, the cosine and sine are u/d and v/d.
    let d = a * a - b * b;
    let u = a * x - b * y;
    let v = a * y - b * x;
    fits(d * d, u * u + v * v)
}

/// Union of rectangles with a common lower left corner at the origin.
#[derive(Clone, Debug)]
pub struct OriginRectangleUnion<T> {
    frontier: BTreeMap<T, T>,
    area: T,
}

impl<T> Default for OriginRectangleUnion<T>
where
    T: Zero,
{
    fn default() -> Self {
        Self {
            frontier: BTreeMap::new(),
            area: T::zero(),
        }
    }
}

impl<T> OriginRectangleUnion<T>
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    pub fn area(&self) -> T {
        self.area
    }

    pub fn dominates(&self, x: T, y: T) -> bool {
        self.frontier
            .range(x..)
            .next()
            .is_some_and(|(_, &h)| h >= y)
    }

    /// Inserts [0,x] × [0,y] and returns the new area.
    pub fn insert(&mut self, x: T, y: T) -> T {
        if self.dominates(x, y) {
            return self.area;
        }
        let mut h = self
            .frontier
            .range(x..)
            .next()
            .map_or(T::zero(), |(_, &v)| v);
        let mut right = x;
        while let Some((&a, &b)) = self.frontier.range(..=x).next_back() {
            self.area = self.area + (right - a) * (y - h);
            if b > y {
                self.frontier.insert(x, y);
                return self.area;
            }
            self.frontier.remove(&a);
            right = a;
            h = b;
        }
        self.area = self.area + right * (y - h);
        self.frontier.insert(x, y);
        self.area
    }
}

/// The union volume and the areas of its horizontal sections must fit in T.
pub fn origin_cuboid_union_volume<T>(boxes: &mut [(T, T, T)]) -> T
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    boxes.sort_unstable_by_key(|b| b.2);
    let mut union = OriginRectangleUnion::default();
    let mut volume = T::zero();
    for &(x, y, z) in boxes.iter().rev() {
        if z == T::zero() {
            break;
        }
        let before = union.area();
        volume = volume + (union.insert(x, y) - before) * z;
    }
    volume
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::exhaustive_sequences};

    #[test]
    fn test_interval_union() {
        use crate::tools::testutil::for_float;
        let intervals: Vec<_> = (-3..=3)
            .flat_map(|a| (a..=3).map(move |b| (a, b)))
            .collect();
        for mut input in exhaustive_sequences(intervals, 0..=4) {
            let expected = (-3..3)
                .filter(|&x| input.iter().any(|&(a, b)| a <= x && x < b))
                .count();
            assert_eq!(interval_union_length(&mut input), expected as i32);
            input.reverse();
            for_float!(|f, value, _tol| {
                let mut sections: Vec<_> = input
                    .iter()
                    .map(|&(a, b)| (f(a as f64 / 2.), f(b as f64 / 2.)))
                    .collect();
                assert_eq!(
                    value(interval_union_length(&mut sections)),
                    expected as f64 / 2.
                );
            });
        }
    }

    #[test]
    fn test_rotation() {
        // Both sides touch at cos θ = 4/5, sin θ = 3/5.
        use crate::tools::testutil::{for_float, integer_cases};
        for k in integer_cases(1..=50000000i128) {
            for j in -1..=1 {
                assert_eq!(
                    rectangle_fits((20 * k, 5 * k), (19 * k + j, 16 * k)),
                    j >= 0
                );
            }
        }
        for_float!(|f, _value, _tol| {
            for k in integer_cases(1..=10000i32) {
                let s = f64::from(k) / 10.;
                for j in -1..=1 {
                    assert_eq!(
                        rectangle_fits(
                            (f(20. * s), f(5. * s)),
                            (f((19. + f64::from(j) / 10.) * s), f(16. * s))
                        ),
                        j >= 0
                    );
                }
            }
        });
        for a in integer_cases(0..=181i32) {
            for b in integer_cases(0..=a) {
                for x in integer_cases(b..=a) {
                    for y in integer_cases(b..=x) {
                        let [u, v, w, h] = [a, b, x, y].map(i128::from);
                        let expected = u <= w
                            || (u * u - v * v).pow(2)
                                <= (u * u + v * v) * (w * w + h * h) - 4 * u * v * w * h;
                        assert_eq!(rectangle_fits((a, b), (x, y)), expected);
                    }
                }
            }
        }
        for a in 1..=12 {
            for b in 1..=a {
                for x in 1..=12 {
                    for y in 1..=x {
                        let integer = rectangle_fits((b, a), (x, y));
                        let (a, b, x, y) = (a as f64, b as f64, x as f64, y as f64);
                        let expected = (0..=1024).any(|i| {
                            let (s, c) =
                                (std::f64::consts::FRAC_PI_4 * (i as f64) / 1024.0).sin_cos();
                            a * c + b * s <= x + 1e-3 && b * c + a * s <= y + 1e-3
                        });
                        assert_eq!(integer, expected);
                        assert_eq!(rectangle_fits((b, a), (x, y)), expected, "{a} {b} {x} {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn test_rectangle_union() {
        let mut rng = Xorshift::default();
        for n in 0..=64 {
            let mut union = OriginRectangleUnion::default();
            let mut ps = Vec::new();
            for _ in 0..n {
                let (x, y) = (rng.rand(12), rng.rand(12));
                ps.push((x, y));
                let area: u64 = (1..=11)
                    .map(|i| {
                        ps.iter()
                            .filter(|p| p.0 >= i)
                            .map(|p| p.1)
                            .max()
                            .unwrap_or(0)
                    })
                    .sum();
                assert_eq!(union.insert(x, y), area);
                assert_eq!(union.area(), area);
                assert_eq!(union.insert(x, y), area);
                for i in 0..12 {
                    for j in 0..12 {
                        assert_eq!(
                            union.dominates(i, j),
                            ps.iter().any(|&(a, b)| a >= i && b >= j)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_cuboid_union() {
        assert_eq!(origin_cuboid_union_volume(&mut [(i64::MAX, 2, 0)]), 0);
        let mut rng = Xorshift::default();
        for n in 0..=100 {
            let mut boxes: Vec<_> = (0..n)
                .map(|_| (rng.rand(20), rng.rand(20), rng.rand(20)))
                .collect();
            let expected: u64 = (1..20)
                .flat_map(|x| (1..20).map(move |y| (x, y)))
                .map(|(x, y)| {
                    boxes
                        .iter()
                        .filter(|b| b.0 >= x && b.1 >= y)
                        .map(|b| b.2)
                        .max()
                        .unwrap_or(0)
                })
                .sum();
            assert_eq!(origin_cuboid_union_volume(&mut boxes), expected);
        }
    }
}
