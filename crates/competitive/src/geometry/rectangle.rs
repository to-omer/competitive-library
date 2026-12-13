use super::{TotalOrd, Zero};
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
pub fn rectangle_fits<T>(inner: (T, T), outer: (T, T)) -> bool
where
    T: Copy + PartialOrd + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    let order = |(a, b)| if a < b { (b, a) } else { (a, b) };
    let (a, b) = order(inner);
    let (x, y) = order(outer);
    if b > y {
        return false;
    }
    if a <= x {
        return true;
    }
    // At simultaneous contact, the cosine and sine are u/d and v/d.
    let d = a * a - b * b;
    let u = a * x - b * y;
    let v = a * y - b * x;
    d * d <= u * u + v * v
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

pub fn origin_cuboid_union_volume<T>(boxes: &mut [(T, T, T)]) -> T
where
    T: Copy + Ord + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    boxes.sort_unstable_by_key(|b| b.2);
    let mut union = OriginRectangleUnion::default();
    let mut volume = T::zero();
    for &(x, y, z) in boxes.iter().rev() {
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
        let intervals: Vec<_> = (-3..=3)
            .flat_map(|a| (a..=3).map(move |b| (a, b)))
            .collect();
        for input in exhaustive_sequences(intervals, 0..=4) {
            let expected = (-3..3)
                .filter(|&x| input.iter().any(|&(a, b)| a <= x && x < b))
                .count();
            let mut sections: Vec<_> = input
                .iter()
                .map(|&(a, b)| (a as f64 / 2.0, b as f64 / 2.0))
                .collect();
            assert_eq!(interval_union_length(&mut sections), expected as f64 / 2.0);
        }
    }

    #[test]
    fn test_rotation() {
        // Both sides touch at cos θ = 4/5, sin θ = 3/5.
        assert!(rectangle_fits((20, 5), (19, 16)));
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
