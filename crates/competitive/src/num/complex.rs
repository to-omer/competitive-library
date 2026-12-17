use super::{Float, One, Scan, ScanSource, Zero};
use std::{
    cmp::Ordering,
    iter::{Product, Sum},
    ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Complex<T> {
    pub re: T,
    pub im: T,
}

impl<T> Complex<T> {
    pub fn new(re: T, im: T) -> Self {
        Self { re, im }
    }
    pub fn transpose(self) -> Self {
        Self::new(self.im, self.re)
    }
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> Complex<U> {
        Complex::new(f(self.re), f(self.im))
    }
}

impl<T> Zero for Complex<T>
where
    T: Zero,
{
    fn zero() -> Self {
        Self::new(T::zero(), T::zero())
    }
}

impl<T> One for Complex<T>
where
    T: Zero + One,
{
    fn one() -> Self {
        Self::new(T::one(), T::zero())
    }
}

impl<T> Complex<T>
where
    T: Zero + One,
{
    pub fn i() -> Self {
        Self::new(T::zero(), T::one())
    }
}

impl<T> Complex<T>
where
    T: Neg<Output = T>,
{
    pub fn rotate90(self) -> Self {
        Self::new(-self.im, self.re)
    }
    pub fn conjugate(self) -> Self {
        Self::new(self.re, -self.im)
    }
}

impl<T> Complex<T>
where
    T: Mul<Output: Add>,
{
    pub fn dot(self, rhs: Self) -> <<T as Mul>::Output as Add>::Output {
        self.re * rhs.re + self.im * rhs.im
    }
}

impl<T> Complex<T>
where
    T: Mul<Output: Sub>,
{
    pub fn cross(self, rhs: Self) -> <<T as Mul>::Output as Sub>::Output {
        self.re * rhs.im - self.im * rhs.re
    }
}

impl<T> Complex<T>
where
    T: Mul<Output: Add> + Clone,
{
    pub fn norm(self) -> <<T as Mul>::Output as Add>::Output {
        self.re.clone() * self.re + self.im.clone() * self.im
    }
}

impl<T> Complex<T>
where
    T: Zero + PartialOrd + Mul<Output: PartialOrd>,
{
    /// Orders arguments in (-π, π], assigning zero to the origin.
    pub fn cmp_by_arg(self, other: Self) -> Ordering {
        fn half<T>(c: &Complex<T>) -> i8
        where
            T: Zero + PartialOrd,
        {
            if c.im < T::zero() {
                -1
            } else if c.im == T::zero() && c.re >= T::zero() {
                0
            } else {
                1
            }
        }
        half(&self).cmp(&half(&other)).then_with(|| {
            (self.re * other.im)
                .partial_cmp(&(self.im * other.re))
                .unwrap()
                .reverse()
        })
    }
}

impl<T> Complex<T>
where
    T: Float,
{
    pub fn polar(r: T, theta: T) -> Self {
        Self::new(r * theta.cos(), r * theta.sin())
    }
    pub fn primitive_nth_root_of_unity(n: T) -> Self {
        let theta = T::TAU / n;
        Self::new(theta.cos(), theta.sin())
    }
    pub fn abs(self) -> T {
        self.re.hypot(self.im)
    }
    pub fn unit(self) -> Self {
        self / self.abs()
    }
    pub fn angle(self) -> T {
        self.im.atan2(self.re)
    }
    pub fn cross_with_error_correction(self, rhs: Self) -> T {
        let p = self.im * rhs.re;
        self.re.mul_add(rhs.im, -p) - self.im.mul_add(rhs.re, -p)
    }
}

impl<T> Add for Complex<T>
where
    T: Add,
{
    type Output = Complex<<T as Add>::Output>;
    fn add(self, rhs: Self) -> Self::Output {
        Complex::new(self.re + rhs.re, self.im + rhs.im)
    }
}

impl<T> Add<T> for Complex<T>
where
    T: Add<Output = T>,
{
    type Output = Self;
    fn add(self, rhs: T) -> Self::Output {
        Self::new(self.re + rhs, self.im)
    }
}

impl<T> Sub for Complex<T>
where
    T: Sub,
{
    type Output = Complex<<T as Sub>::Output>;
    fn sub(self, rhs: Self) -> Self::Output {
        Complex::new(self.re - rhs.re, self.im - rhs.im)
    }
}

impl<T> Sub<T> for Complex<T>
where
    T: Sub<Output = T>,
{
    type Output = Self;
    fn sub(self, rhs: T) -> Self::Output {
        Self::new(self.re - rhs, self.im)
    }
}

impl<T, U> Mul for Complex<T>
where
    T: Clone + Mul,
    <T as Mul>::Output: Add<Output = U> + Sub<Output = U>,
{
    type Output = Complex<U>;
    fn mul(self, rhs: Self) -> Self::Output {
        Complex::new(
            self.re.clone() * rhs.re.clone() - self.im.clone() * rhs.im.clone(),
            self.re * rhs.im + self.im * rhs.re,
        )
    }
}

impl<T> Mul<T> for Complex<T>
where
    T: Clone + Mul,
{
    type Output = Complex<<T as Mul>::Output>;
    fn mul(self, rhs: T) -> Self::Output {
        Complex::new(self.re * rhs.clone(), self.im * rhs)
    }
}

impl<T> Div for Complex<T>
where
    T: Clone + Add<Output = T> + Sub<Output = T> + Mul<Output = T> + Div,
{
    type Output = Complex<<T as Div>::Output>;
    fn div(self, rhs: Self) -> Self::Output {
        let d = rhs.re.clone() * rhs.re.clone() + rhs.im.clone() * rhs.im.clone();
        Complex::new(
            (self.re.clone() * rhs.re.clone() + self.im.clone() * rhs.im.clone()) / d.clone(),
            (self.im * rhs.re - self.re * rhs.im) / d,
        )
    }
}

impl<T> Div<T> for Complex<T>
where
    T: Clone + Div,
{
    type Output = Complex<<T as Div>::Output>;
    fn div(self, rhs: T) -> Self::Output {
        Complex::new(self.re / rhs.clone(), self.im / rhs)
    }
}

impl<T> Neg for Complex<T>
where
    T: Neg,
{
    type Output = Complex<<T as Neg>::Output>;
    fn neg(self) -> Self::Output {
        Complex::new(-self.re, -self.im)
    }
}

macro_rules! impl_complex_ref_binop {
    (impl<$T:ident> $imp:ident $method:ident ($l:ty, $r:ty) where $($w:ident)*) => {
        impl<$T> $imp<$r> for &$l
        where
            $T: Clone $(+ $w<Output = $T>)*,
        {
            type Output = <$l as $imp<$r>>::Output;
            fn $method(self, rhs: $r) -> <$l as $imp<$r>>::Output {
                $imp::$method(self.clone(), rhs)
            }
        }
        impl<$T> $imp<&$r> for $l
        where
            $T: Clone $(+ $w<Output = $T>)*,
        {
            type Output = <$l as $imp<$r>>::Output;
            fn $method(self, rhs: &$r) -> <$l as $imp<$r>>::Output {
                $imp::$method(self, rhs.clone())
            }
        }
        impl<$T> $imp<&$r> for &$l
        where
            $T: Clone $(+ $w<Output = $T>)*,
        {
            type Output = <$l as $imp<$r>>::Output;
            fn $method(self, rhs: &$r) -> <$l as $imp<$r>>::Output {
                $imp::$method(self.clone(), rhs.clone())
            }
        }
    };
}

impl_complex_ref_binop!(impl<T> Add add (Complex<T>, Complex<T>) where Add);

impl_complex_ref_binop!(impl<T> Add add (Complex<T>, T) where Add);

impl_complex_ref_binop!(impl<T> Sub sub (Complex<T>, Complex<T>) where Sub);

impl_complex_ref_binop!(impl<T> Sub sub (Complex<T>, T) where Sub);

impl_complex_ref_binop!(impl<T> Mul mul (Complex<T>, Complex<T>) where Add Sub Mul);

impl_complex_ref_binop!(impl<T> Mul mul (Complex<T>, T) where Mul);

impl_complex_ref_binop!(impl<T> Div div (Complex<T>, Complex<T>) where Add Sub Mul Div);

impl_complex_ref_binop!(impl<T> Div div (Complex<T>, T) where Div);

macro_rules! impl_complex_ref_unop {
    (impl<$T:ident> $imp:ident $method:ident ($t:ty) where $($w:ident)*) => {
        impl<$T> $imp for &$t
        where
            $T: Clone $(+ $w<Output = $T>)*,
        {
            type Output = <$t as $imp>::Output;
            fn $method(self) -> <$t as $imp>::Output {
                $imp::$method(self.clone())
            }
        }
    };
}

impl_complex_ref_unop!(impl<T> Neg neg (Complex<T>) where Neg);

macro_rules! impl_complex_op_assign {
    (impl<$T:ident> $imp:ident $method:ident ($l:ty, $r:ty) $fromimp:ident $frommethod:ident where $($w:ident)*) => {
        impl<$T> $imp<$r> for $l
        where
            $T: Clone $(+ $w<Output = $T>)*,
        {
            fn $method(&mut self, rhs: $r) {
                *self = $fromimp::$frommethod(self.clone(), rhs);
            }
        }
        impl<$T> $imp<&$r> for $l
        where
            $T: Clone $(+ $w<Output = $T>)*,
        {
            fn $method(&mut self, rhs: &$r) {
                $imp::$method(self, rhs.clone());
            }
        }
    };
}

impl_complex_op_assign!(impl<T> AddAssign add_assign (Complex<T>, Complex<T>) Add add where Add);

impl_complex_op_assign!(impl<T> AddAssign add_assign (Complex<T>, T) Add add where Add);

impl_complex_op_assign!(impl<T> SubAssign sub_assign (Complex<T>, Complex<T>) Sub sub where Sub);

impl_complex_op_assign!(impl<T> SubAssign sub_assign (Complex<T>, T) Sub sub where Sub);

impl_complex_op_assign!(impl<T> MulAssign mul_assign (Complex<T>, Complex<T>) Mul mul where Add Sub Mul);

impl_complex_op_assign!(impl<T> MulAssign mul_assign (Complex<T>, T) Mul mul where Mul);

impl_complex_op_assign!(impl<T> DivAssign div_assign (Complex<T>, Complex<T>) Div div where Add Sub Mul Div);

impl_complex_op_assign!(impl<T> DivAssign div_assign (Complex<T>, T) Div div where Div);

macro_rules! impl_complex_fold {
    (impl<$T:ident> $imp:ident $method:ident ($t:ty) $identimp:ident $identmethod:ident $fromimp:ident $frommethod:ident where $($w:ident)* $(+ $x:ident)*) => {
        impl<$T> $imp for $t
        where
            $T: $identimp $(+ $w<Output = $T>)* $(+ $x)*,
        {
            fn $method<I: Iterator<Item = Self>>(iter: I) -> Self {
                iter.fold(<Self as $identimp>::$identmethod(), $fromimp::$frommethod)
            }
        }
        impl<'a, $T: 'a> $imp<&'a $t> for $t
        where
            $T: Clone + $identimp $(+ $w<Output = $T>)* $(+ $x)*,
        {
            fn $method<I: Iterator<Item = &'a $t>>(iter: I) -> Self {
                iter.fold(<Self as $identimp>::$identmethod(), $fromimp::$frommethod)
            }
        }
    };
}

impl_complex_fold!(impl<T> Sum sum (Complex<T>) Zero zero Add add where Add);

impl_complex_fold!(impl<T> Product product (Complex<T>) One one Mul mul where Add Sub Mul + Zero + Clone);

impl<T: Scan> Scan for Complex<T> {
    type Output = Complex<<T as Scan>::Output>;
    fn scan<I: ScanSource>(iter: &mut I) -> Option<Self::Output> {
        Some(Complex::new(
            <T as Scan>::scan(iter)?,
            <T as Scan>::scan(iter)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        FastIterPrint, FastOutput, IterPrint,
        testutil::{for_float, integer_cases, integer_pairs},
    };

    #[test]
    fn direction_and_determinant() {
        for (x, y) in integer_pairs(-127i8..=127) {
            let z = Complex::new(x, y);
            assert_eq!(z.rotate90(), Complex::new(-y, x));
            for (a, b) in [
                (-1, 0),
                (0, 0),
                (1, 0),
                (1, 1),
                (0, 1),
                (-1, -1),
                (0, -1),
                (1, -1),
            ] {
                let w = Complex::new(a, b);
                let angle = |z: Complex<i8>| f64::from(z.im).atan2(f64::from(z.re));
                assert_eq!(
                    z.map(i32::from).cmp_by_arg(w.map(i32::from)),
                    angle(z).partial_cmp(&angle(w)).unwrap()
                );
            }
        }
        for_float!(|f, value, _tol| {
            for n in integer_cases(1i32..=10_000) {
                let k = f64::from(n);
                let a = Complex::new(f(k), f(k + 1.));
                let b = Complex::new(f(k - 1.), f(k));
                assert_eq!(value(a.cross_with_error_correction(b)), 1.);
                assert_eq!(value(b.cross_with_error_correction(a)), -1.);
            }
        });
        for n in integer_cases(10_001i32..=1_000_000_000) {
            let k = f64::from(n);
            let a = Complex::new(k, k + 1.);
            let b = Complex::new(k - 1., k);
            assert_eq!(a.cross_with_error_correction(b), 1.);
            assert_eq!(b.cross_with_error_correction(a), -1.);
        }
    }

    #[test]
    fn print_coordinates() {
        let mut fast = Vec::new();
        let mut text = Vec::new();
        let mut expected = String::new();
        {
            let mut output = FastOutput::new(&mut fast);
            for (i, (x, y)) in integer_pairs(i16::MIN..=i16::MAX).enumerate() {
                let p = Complex::new(x, y);
                p.iter_print(&mut text, "/", i == 0).unwrap();
                p.fast_iter_print(&mut output, "/", i == 0);
                if i > 0 {
                    expected.push('/');
                }
                expected.push_str(&format!("{x}/{y}"));
            }
            output.flush();
        }
        assert_eq!(text, expected.as_bytes());
        assert_eq!(fast, text);
    }
}
