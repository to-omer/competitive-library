use super::WithEpsilon;
use std::cmp::Ordering;

pub trait ApproxOrd {
    fn approx_eq(&self, other: &Self) -> bool;
    fn approx_cmp(&self, other: &Self) -> Ordering;
}

macro_rules! impl_approx_zero_for_int {
    ($($t:ty)*) => {
        $(impl ApproxOrd for $t {
            fn approx_eq(&self, other: &Self) -> bool {
                self.eq(other)
            }
            fn approx_cmp(&self, other: &Self) -> Ordering {
                self.cmp(other)
            }
        })*
    };
}

impl_approx_zero_for_int!(u8 u16 u32 u64 u128 usize i8 i16 i32 i64 i128 isize);

macro_rules! impl_approx_float {
    ($($t:ty)*) => {
        $(impl ApproxOrd for $t {
            fn approx_eq(&self, other: &Self) -> bool {
                (self - other).abs() < 1e-8
            }
            fn approx_cmp(&self, other: &Self) -> Ordering {
                if self.approx_eq(other) {
                    Ordering::Equal
                } else {
                    self.total_cmp(other)
                }
            }
        }
        impl<const EPSILON: u64> ApproxOrd for WithEpsilon<$t, EPSILON> {
            fn approx_eq(&self, other: &Self) -> bool {
                (self.0 - other.0).abs() < f64::from_bits(EPSILON) as $t
            }

            fn approx_cmp(&self, other: &Self) -> Ordering {
                if self.approx_eq(other) {
                    Ordering::Equal
                } else {
                    self.0.total_cmp(&other.0)
                }
            }
        })*
    };
}

impl_approx_float!(f32 f64);

#[derive(Debug, Default, Clone, Copy)]
#[repr(transparent)]
pub struct Approx<T>(pub T)
where
    T: ApproxOrd;

impl<T> PartialEq for Approx<T>
where
    T: ApproxOrd,
{
    fn eq(&self, other: &Self) -> bool {
        self.0.approx_eq(&other.0)
    }
}

impl<T> Eq for Approx<T> where T: ApproxOrd {}

impl<T> PartialOrd for Approx<T>
where
    T: ApproxOrd,
{
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Approx<T>
where
    T: ApproxOrd,
{
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.approx_cmp(&other.0)
    }
}
