use super::WithEpsilon;
use std::cmp::Ordering;

/// Floats compare equal below the absolute tolerance or within the rounding
/// allowance of the terms. Use a strict order instead for sorting.
pub trait ApproxOrd {
    fn approx_eq(&self, other: &Self) -> bool {
        self.approx_cmp(other).is_eq()
    }

    fn approx_cmp(&self, other: &Self) -> Ordering;

    /// Compares two results using the terms before cancellation to estimate roundoff.
    fn approx_cmp_with_terms<I>(&self, other: &Self, _terms: impl FnOnce() -> I) -> Ordering
    where
        Self: Sized,
        I: IntoIterator<Item = Self>,
    {
        self.approx_cmp(other)
    }
}

macro_rules! impl_approx_int {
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

impl_approx_int!(u8 u16 u32 u64 u128 usize i8 i16 i32 i64 i128 isize);

macro_rules! impl_approx_float {
    ($($t:ty)*) => {$(
        impl ApproxOrd for $t {
            #[inline]
            fn approx_cmp(&self, other: &Self) -> Ordering {
                self.approx_cmp_with_terms(other, || [*self, *other])
            }

            #[inline]
            fn approx_cmp_with_terms<I>(
                &self, other: &Self, terms: impl FnOnce() -> I,
            ) -> Ordering
            where
                I: IntoIterator<Item = Self>,
            {
                WithEpsilon::<_, { 1e-8_f64.to_bits() }>(*self)
                    .approx_cmp_with_terms(&WithEpsilon(*other), || terms().into_iter().map(WithEpsilon))
            }
        }

        impl<const EPSILON: u64> ApproxOrd for WithEpsilon<$t, EPSILON> {
            #[inline]
            fn approx_cmp(&self, other: &Self) -> Ordering {
                self.approx_cmp_with_terms(other, || [*self, *other])
            }

            #[inline]
            fn approx_cmp_with_terms<I>(
                &self, other: &Self, terms: impl FnOnce() -> I,
            ) -> Ordering
            where
                I: IntoIterator<Item = Self>,
            {
                let delta = self.0 - other.0;
                let diff = delta.abs();
                // Account for rounding in composed products, e.g. plane normals.
                let unit = 32. * <$t>::EPSILON;
                let roundoff = terms().into_iter().fold(0., |sum, t| sum + unit * t.0.abs());
                if diff.is_finite() && (diff < f64::from_bits(EPSILON) as $t || diff <= roundoff) {
                    Ordering::Equal
                } else if delta > 0. {
                    Ordering::Greater
                } else if delta < 0. {
                    Ordering::Less
                } else {
                    self.0.total_cmp(&other.0)
                }
            }
        }
    )*};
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::{for_float, integer_pairs};

    #[test]
    fn comparisons() {
        for (a, b) in integer_pairs(i8::MIN..=i8::MAX) {
            assert_eq!(Approx(a).cmp(&Approx(b)), a.cmp(&b));
            assert_eq!(a.approx_eq(&b), a == b);
            assert_eq!(
                a.approx_cmp_with_terms(&b, || [i8::MIN, i8::MAX]),
                a.cmp(&b)
            );
        }
        for_float!(|f, _value, _tol, eps| {
            for i in -16i32..=16 {
                let x = f(eps * i as f64 / 8.);
                let expected = if i.abs() < 8 {
                    Ordering::Equal
                } else {
                    i.cmp(&0)
                };
                assert_eq!(Approx(x).cmp(&Approx(f(0.))), expected);
                assert_eq!(Approx(x) == Approx(f(0.)), expected.is_eq());
            }
            for n in -16..=16 {
                let v = f(n as f64);
                assert_eq!(
                    v.approx_cmp_with_terms(&f(0.), || [f(1e17), f(-1e17)]),
                    Ordering::Equal
                );
                assert_eq!(v.approx_cmp_with_terms(&f(0.), || [v]), n.cmp(&0));
            }
        });
        for x in [f64::MAX, -f64::MAX, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Approx(x), Approx(x));
            assert_eq!(x.approx_cmp(&x.signum()), x.total_cmp(&x.signum()));
            if x.is_finite() {
                assert_ne!(Approx(x), Approx(x / 2.));
            }
        }
        for k in -12..=0 {
            let a = WithEpsilon::<_, 0>(10f64.powi(k));
            assert_eq!(Approx(a), Approx(a));
            assert_ne!(Approx(a), Approx(WithEpsilon(0.)));
        }
    }
}
