use super::{ApproxOrd, Complex, Float, WithEpsilon, Zero};
use std::{
    cmp::Ordering,
    ops::{Add, Mul, Sub},
};

pub trait Ccwable:
    ApproxOrd + Copy + Zero + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self>
{
}

impl Ccwable for i8 {}
impl Ccwable for i16 {}
impl Ccwable for i32 {}
impl Ccwable for i64 {}
impl Ccwable for i128 {}
impl Ccwable for isize {}
impl Ccwable for f32 {}
impl Ccwable for f64 {}

impl<T, const EPSILON: u64> Ccwable for WithEpsilon<T, EPSILON>
where
    T: Float,
    Self: ApproxOrd,
{
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ccw {
    /// a--b--c
    OnlineFront = -2,
    /// a--b-vc
    Clockwise = -1,
    /// a--c--b
    OnSegment = 0,
    /// a--b-^c
    CounterClockwise = 1,
    /// c--a--b
    OnlineBack = 2,
}

impl Ccw {
    #[inline(always)]
    pub fn new<T>(a: Complex<T>, b: Complex<T>, c: Complex<T>) -> Self
    where
        T: Ccwable,
    {
        let x = b - a;
        let y = c - a;
        match orientation(x, y) {
            Ordering::Less => Self::Clockwise,
            Ordering::Greater => Self::CounterClockwise,
            Ordering::Equal => {
                if dot_sign(x, y).is_lt() {
                    Self::OnlineBack
                } else if dot_sign(a - b, c - b).is_lt() {
                    Self::OnlineFront
                } else {
                    Self::OnSegment
                }
            }
        }
    }

    pub fn new_open<T>(a: Complex<T>, b: Complex<T>, c: Complex<T>) -> Self
    where
        T: Ccwable,
    {
        let x = b - a;
        let y = c - a;
        match orientation(x, y) {
            Ordering::Less => Self::Clockwise,
            Ordering::Greater => Self::CounterClockwise,
            Ordering::Equal => {
                if dot_sign(x, y).is_le() {
                    Self::OnlineBack
                } else if dot_sign(a - b, c - b).is_le() {
                    Self::OnlineFront
                } else {
                    Self::OnSegment
                }
            }
        }
    }
}

#[inline]
pub fn orientation<T>(a: Complex<T>, b: Complex<T>) -> Ordering
where
    T: Copy + ApproxOrd + Mul<Output = T>,
{
    (a.re * b.im).approx_cmp(&(a.im * b.re))
}

#[inline]
pub fn dot_sign<T>(a: Complex<T>, b: Complex<T>) -> Ordering
where
    T: Copy + ApproxOrd + Zero + Add<Output = T> + Mul<Output = T>,
{
    let (x, y) = (a.re * b.re, a.im * b.im);
    (x + y).approx_cmp_with_terms(&T::zero(), || [x, y])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::{exhaustive_sequences, for_float};

    #[test]
    fn orientation_and_endpoints() {
        let grid = (-3i8..=3).flat_map(|x| (-3..=3).map(move |y| Complex::new(x, y)));
        for ps in exhaustive_sequences(grid, 3..=3) {
            let [a, b, c] = [ps[0], ps[1], ps[2]];
            let [p, q, r] = [a, b, c].map(|v| v.map(i128::from));
            let det = (q.re - p.re) * (r.im - p.im) - (q.im - p.im) * (r.re - p.re);
            let back = (q - p).dot(r - p);
            let front = (p - q).dot(r - q);
            for open in [false, true] {
                let expected = if det > 0 {
                    Ccw::CounterClockwise
                } else if det < 0 {
                    Ccw::Clockwise
                } else if back < i128::from(open) {
                    Ccw::OnlineBack
                } else if front < i128::from(open) {
                    Ccw::OnlineFront
                } else {
                    Ccw::OnSegment
                };
                assert_eq!(
                    if open {
                        Ccw::new_open(a, b, c)
                    } else {
                        Ccw::new(a, b, c)
                    },
                    expected
                );
            }
        }
        for_float!(|f, _value, _tol, eps| {
            for scale in [0.1, 1., 10., 100., 10000.] {
                for i in -8i32..=8 {
                    let a = Complex::new(f(0.), f(0.));
                    let b = Complex::new(f(scale), f(0.));
                    let c = Complex::new(f(scale * 0.5), f(eps * (i as f64 / 3.5) / scale));
                    let expected = if i.abs() <= 3 {
                        Ccw::OnSegment
                    } else if i < 0 {
                        Ccw::Clockwise
                    } else {
                        Ccw::CounterClockwise
                    };
                    assert_eq!(Ccw::new(a, b, c), expected);
                    assert_eq!(Ccw::new_open(a, b, c), expected);
                }
            }
        });
    }
}
