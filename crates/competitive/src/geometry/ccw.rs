use super::{Approx, ApproxOrd, Complex, Float, WithEpsilon, Zero};
use std::{
    cmp::Ordering,
    ops::{Add, Mul, Sub},
};

pub trait Ccwable:
    ApproxOrd + Copy + Zero + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self>
{
    /// A common comparison scale for distances and absolute scalar lengths.
    fn length_key(v: Complex<Self>) -> Self {
        v.norm()
    }

    fn radius_key(r: Self) -> Self {
        r * r
    }
}

impl Ccwable for i8 {}

impl Ccwable for i16 {}

impl Ccwable for i32 {}

impl Ccwable for i64 {}

impl Ccwable for i128 {}

impl Ccwable for isize {}

macro_rules! impl_float_ccwable {
    ($($t:ty)*) => {$(
        impl Ccwable for $t {
            #[inline]
            fn length_key(v: Complex<Self>) -> Self {
                v.abs()
            }

            #[inline]
            fn radius_key(r: Self) -> Self {
                r.abs()
            }
        }
    )*};
}

impl_float_ccwable!(f32 f64);

impl<T, const EPSILON: u64> Ccwable for WithEpsilon<T, EPSILON>
where
    T: Float,
    Self: ApproxOrd,
{
    fn length_key(v: Complex<Self>) -> Self {
        v.abs()
    }

    fn radius_key(r: Self) -> Self {
        r.abs()
    }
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
    pub fn new<T>(a: Complex<T>, b: Complex<T>, c: Complex<T>) -> Self
    where
        T: Ccwable,
    {
        let x = b - a;
        let y = c - a;
        let zero = T::zero();
        match x.cross(y).approx_cmp(&zero) {
            Ordering::Less => Self::Clockwise,
            Ordering::Greater => Self::CounterClockwise,
            Ordering::Equal => {
                if Approx(x.dot(y)) < Approx(zero) {
                    Self::OnlineBack
                } else if Approx((a - b).dot(c - b)) < Approx(zero) {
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
        let zero = T::zero();
        match x.cross(y).approx_cmp(&zero) {
            Ordering::Less => Self::Clockwise,
            Ordering::Greater => Self::CounterClockwise,
            Ordering::Equal => {
                if Approx(x.dot(y)) <= Approx(zero) {
                    Self::OnlineBack
                } else if Approx((a - b).dot(c - b)) <= Approx(zero) {
                    Self::OnlineFront
                } else {
                    Self::OnSegment
                }
            }
        }
    }
}
