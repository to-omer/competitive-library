use super::{super::karatsuba::schoolbook, *};
use std::{
    mem::take,
    ops::{
        Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Rem, RemAssign, Shl, ShlAssign, Shr,
        ShrAssign, Sub, SubAssign,
    },
};

impl<T, C> AddAssign<T> for FormalPowerSeries<T, C>
where
    T: Clone + Add<Output = T>,
{
    fn add_assign(&mut self, rhs: T) {
        if let Some(x) = self.data.first_mut() {
            *x = x.clone() + rhs;
        } else {
            self.data.push(rhs);
        }
    }
}
impl<T, C> SubAssign<T> for FormalPowerSeries<T, C>
where
    T: Clone + Zero + Sub<Output = T>,
{
    fn sub_assign(&mut self, rhs: T) {
        if self.length() == 0 {
            self.data.push(T::zero());
        }
        self[0] = self[0].clone() - rhs;
    }
}
impl<T, C> MulAssign<T> for FormalPowerSeries<T, C>
where
    T: Clone + Mul<Output = T>,
{
    fn mul_assign(&mut self, rhs: T) {
        for x in self.iter_mut() {
            *x = x.clone() * rhs.clone();
        }
    }
}
impl<T, C> DivAssign<T> for FormalPowerSeries<T, C>
where
    T: Clone + One + Div<Output = T> + MulAssign,
    C: ConvolveSteps,
{
    fn div_assign(&mut self, rhs: T) {
        let rinv = T::one() / rhs;
        for x in self.iter_mut() {
            x.mul_assign(rinv.clone());
        }
    }
}
macro_rules! impl_fps_single_binop {
    ($imp:ident, $method:ident, $imp_assign:ident, $method_assign:ident) => {
        impl<T, C> $imp_assign<&T> for FormalPowerSeries<T, C>
        where
            T: Clone,
            FormalPowerSeries<T, C>: $imp_assign<T>,
        {
            fn $method_assign(&mut self, rhs: &T) {
                $imp_assign::$method_assign(self, rhs.clone());
            }
        }
        impl<T, C> $imp<T> for FormalPowerSeries<T, C>
        where
            FormalPowerSeries<T, C>: $imp_assign<T>,
        {
            type Output = Self;
            fn $method(mut self, rhs: T) -> Self::Output {
                $imp_assign::$method_assign(&mut self, rhs);
                self
            }
        }
        impl<T, C> $imp<&T> for FormalPowerSeries<T, C>
        where
            T: Clone,
            FormalPowerSeries<T, C>: $imp_assign<T>,
        {
            type Output = Self;
            fn $method(mut self, rhs: &T) -> Self::Output {
                $imp_assign::$method_assign(&mut self, rhs.clone());
                self
            }
        }
        impl<T, C> $imp<T> for &FormalPowerSeries<T, C>
        where
            T: Clone,
            FormalPowerSeries<T, C>: $imp_assign<T>,
        {
            type Output = FormalPowerSeries<T, C>;
            fn $method(self, rhs: T) -> Self::Output {
                $imp::$method(self.clone(), rhs)
            }
        }
        impl<T, C> $imp<&T> for &FormalPowerSeries<T, C>
        where
            T: Clone,
            FormalPowerSeries<T, C>: $imp_assign<T>,
        {
            type Output = FormalPowerSeries<T, C>;
            fn $method(self, rhs: &T) -> Self::Output {
                $imp::$method(self.clone(), rhs)
            }
        }
    };
}
impl_fps_single_binop!(Add, add, AddAssign, add_assign);
impl_fps_single_binop!(Sub, sub, SubAssign, sub_assign);
impl_fps_single_binop!(Mul, mul, MulAssign, mul_assign);
impl_fps_single_binop!(Div, div, DivAssign, div_assign);

impl<T, C> AddAssign<&Self> for FormalPowerSeries<T, C>
where
    T: Clone + Add<Output = T>,
{
    fn add_assign(&mut self, rhs: &Self) {
        for (x, y) in self.iter_mut().zip(rhs.iter()) {
            *x = x.clone() + y.clone();
        }
        if self.length() < rhs.length() {
            self.data.extend_from_slice(&rhs.data[self.length()..]);
        }
    }
}
impl<T, C> SubAssign<&Self> for FormalPowerSeries<T, C>
where
    T: Clone + Zero + Sub<Output = T>,
{
    fn sub_assign(&mut self, rhs: &Self) {
        if self.length() < rhs.length() {
            self.resize(rhs.length());
        }
        for (x, y) in self.iter_mut().zip(rhs.iter()) {
            *x = x.clone() - y.clone();
        }
    }
}

macro_rules! impl_fps_binop_addsub {
    ($imp:ident, $method:ident, $imp_assign:ident, $method_assign:ident) => {
        impl<T, C> $imp_assign for FormalPowerSeries<T, C>
        where
            for<'a> FormalPowerSeries<T, C>: $imp_assign<&'a FormalPowerSeries<T, C>>,
        {
            fn $method_assign(&mut self, rhs: Self) {
                $imp_assign::$method_assign(self, &rhs);
            }
        }
        impl<T, C> $imp for FormalPowerSeries<T, C>
        where
            for<'a> FormalPowerSeries<T, C>: $imp_assign<&'a FormalPowerSeries<T, C>>,
        {
            type Output = Self;
            fn $method(mut self, rhs: Self) -> Self::Output {
                $imp_assign::$method_assign(&mut self, &rhs);
                self
            }
        }
        impl<T, C> $imp<&FormalPowerSeries<T, C>> for FormalPowerSeries<T, C>
        where
            for<'a> FormalPowerSeries<T, C>: $imp_assign<&'a FormalPowerSeries<T, C>>,
        {
            type Output = Self;
            fn $method(mut self, rhs: &FormalPowerSeries<T, C>) -> Self::Output {
                $imp_assign::$method_assign(&mut self, rhs);
                self
            }
        }
        impl<T, C> $imp<FormalPowerSeries<T, C>> for &FormalPowerSeries<T, C>
        where
            T: Clone,
            for<'a> FormalPowerSeries<T, C>: $imp_assign<&'a FormalPowerSeries<T, C>>,
        {
            type Output = FormalPowerSeries<T, C>;
            fn $method(self, rhs: FormalPowerSeries<T, C>) -> Self::Output {
                let mut self_ = self.clone();
                $imp_assign::$method_assign(&mut self_, &rhs);
                self_
            }
        }
        impl<T, C> $imp<&FormalPowerSeries<T, C>> for &FormalPowerSeries<T, C>
        where
            T: Clone,
            for<'a> FormalPowerSeries<T, C>: $imp_assign<&'a FormalPowerSeries<T, C>>,
        {
            type Output = FormalPowerSeries<T, C>;
            fn $method(self, rhs: &FormalPowerSeries<T, C>) -> Self::Output {
                let mut self_ = self.clone();
                $imp_assign::$method_assign(&mut self_, rhs);
                self_
            }
        }
    };
}
impl_fps_binop_addsub!(Add, add, AddAssign, add_assign);
impl_fps_binop_addsub!(Sub, sub, SubAssign, sub_assign);

impl<T, C> Mul for FormalPowerSeries<T, C>
where
    C: ConvolveSteps<T = Vec<T>>,
{
    type Output = Self;
    fn mul(self, rhs: Self) -> Self::Output {
        Self::from_vec(C::convolve(self.data, rhs.data))
    }
}
impl<T, C> Div for FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: ConvolveSteps<T = Vec<T>>,
{
    type Output = Self;
    fn div(mut self, mut rhs: Self) -> Self::Output {
        self.trim_tail_zeros();
        rhs.trim_tail_zeros();
        if self.length() < rhs.length() {
            return Self::zero();
        }
        self.data.reverse();
        rhs.data.reverse();
        let n = self.length() - rhs.length() + 1;
        self.truncate(n);
        self.quotient_prefix(&rhs, n).reversed()
    }
}
impl<T, C> Rem for FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: ConvolveSteps<T = Vec<T>>,
{
    type Output = Self;
    fn rem(self, rhs: Self) -> Self::Output {
        self.div_rem(rhs).1
    }
}

impl<T, C> Mul<&FormalPowerSeries<T, C>> for &FormalPowerSeries<T, C>
where
    T: Clone,
    C: ConvolveSteps<T = Vec<T>>,
{
    type Output = FormalPowerSeries<T, C>;
    fn mul(self, rhs: &FormalPowerSeries<T, C>) -> Self::Output {
        Self::Output::from_vec(C::convolve_ref(&self.data, &rhs.data))
    }
}

impl<T> Mul for FormalPowerSeries<T>
where
    T: Clone + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    type Output = Self;
    fn mul(self, rhs: Self) -> Self::Output {
        &self * &rhs
    }
}
impl<T> Mul<&FormalPowerSeries<T>> for &FormalPowerSeries<T>
where
    T: Clone + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    type Output = FormalPowerSeries<T>;
    fn mul(self, rhs: &FormalPowerSeries<T>) -> Self::Output {
        Self::Output::from_vec(Karatsuba::convolve(&self.data, &rhs.data))
    }
}
impl<T> Mul for FormalPowerSeries<T, ()>
where
    T: Clone + Zero + Add<Output = T> + Mul<Output = T>,
{
    type Output = Self;
    fn mul(self, rhs: Self) -> Self::Output {
        &self * &rhs
    }
}
impl<T> Mul<&FormalPowerSeries<T, ()>> for &FormalPowerSeries<T, ()>
where
    T: Clone + Zero + Add<Output = T> + Mul<Output = T>,
{
    type Output = FormalPowerSeries<T, ()>;
    fn mul(self, rhs: &FormalPowerSeries<T, ()>) -> Self::Output {
        if self.length() == 0 || rhs.length() == 0 {
            return Self::Output::zero();
        }
        let mut out = Self::Output::zeros(self.length() + rhs.length() - 1);
        schoolbook(&self.data, &rhs.data, &mut out.data);
        out
    }
}
macro_rules! impl_fps_long_division {
    ($($C:ty),*) => {$(
        impl<T> FormalPowerSeries<T, $C> {
            /// Long division using coefficient division at each step, including integer truncation.
            /// The last coefficient of the divisor must be nonzero. The remainder keeps
            /// trailing zeros so that coefficients need neither zero nor equality tests.
            pub fn div_rem(mut self, mut rhs: Self) -> (Self, Self)
            where
                T: Clone + Sub<Output = T> + Mul<Output = T> + Div<Output = T>,
            {
                let leading = rhs.data.pop().expect("division by the zero polynomial");
                let n = rhs.length();
                for k in (n..self.length()).rev() {
                    let q = self[k].clone() / leading.clone();
                    for (x, y) in self.data[k - n..k].iter_mut().zip(&rhs) {
                        *x = x.clone() - q.clone() * y.clone();
                    }
                    self[k] = q;
                }
                let quotient = self.data.split_off(n.min(self.length()));
                (Self::from_vec(quotient), self)
            }
        }
        impl<T> DivAssign<T> for FormalPowerSeries<T, $C>
        where
            T: Clone + Div<Output = T>,
        {
            fn div_assign(&mut self, rhs: T) {
                for x in self.iter_mut() {
                    *x = x.clone() / rhs.clone();
                }
            }
        }
        impl<T> Div for FormalPowerSeries<T, $C>
        where
            T: Clone + Sub<Output = T> + Mul<Output = T> + Div<Output = T>,
        {
            type Output = Self;
            fn div(self, rhs: Self) -> Self::Output {
                self.div_rem(rhs).0
            }
        }
        impl<T> Rem for FormalPowerSeries<T, $C>
        where
            T: Clone + Sub<Output = T> + Mul<Output = T> + Div<Output = T>,
        {
            type Output = Self;
            fn rem(self, rhs: Self) -> Self::Output {
                self.div_rem(rhs).1
            }
        }
    )*};
}
impl_fps_long_division!(Karatsuba, ());

macro_rules! impl_fps_binop_conv {
    ($imp:ident, $method:ident, $imp_assign:ident, $method_assign:ident) => {
        impl<T, C> $imp_assign for FormalPowerSeries<T, C>
        where
            FormalPowerSeries<T, C>: $imp<Output = FormalPowerSeries<T, C>>,
        {
            fn $method_assign(&mut self, rhs: Self) {
                *self = $imp::$method(Self::from_vec(take(&mut self.data)), rhs);
            }
        }
        impl<T, C> $imp_assign<&Self> for FormalPowerSeries<T, C>
        where
            T: Clone,
            FormalPowerSeries<T, C>: $imp<Output = FormalPowerSeries<T, C>>,
        {
            fn $method_assign(&mut self, rhs: &Self) {
                $imp_assign::$method_assign(self, rhs.clone());
            }
        }
        impl<T, C> $imp<&FormalPowerSeries<T, C>> for FormalPowerSeries<T, C>
        where
            T: Clone,
            FormalPowerSeries<T, C>: $imp<Output = FormalPowerSeries<T, C>>,
        {
            type Output = Self;
            fn $method(self, rhs: &FormalPowerSeries<T, C>) -> Self::Output {
                $imp::$method(self, rhs.clone())
            }
        }
        impl<T, C> $imp<FormalPowerSeries<T, C>> for &FormalPowerSeries<T, C>
        where
            T: Clone,
            FormalPowerSeries<T, C>: $imp<Output = FormalPowerSeries<T, C>>,
        {
            type Output = FormalPowerSeries<T, C>;
            fn $method(self, rhs: FormalPowerSeries<T, C>) -> Self::Output {
                $imp::$method(self.clone(), rhs)
            }
        }
    };
}
macro_rules! impl_fps_binop_divrem_ref {
    ($imp:ident, $method:ident) => {
        impl<T, C> $imp<&FormalPowerSeries<T, C>> for &FormalPowerSeries<T, C>
        where
            T: Clone,
            FormalPowerSeries<T, C>: $imp<Output = FormalPowerSeries<T, C>>,
        {
            type Output = FormalPowerSeries<T, C>;
            fn $method(self, rhs: &FormalPowerSeries<T, C>) -> Self::Output {
                $imp::$method(self.clone(), rhs.clone())
            }
        }
    };
}
impl_fps_binop_divrem_ref!(Div, div);
impl_fps_binop_divrem_ref!(Rem, rem);
impl_fps_binop_conv!(Mul, mul, MulAssign, mul_assign);
impl_fps_binop_conv!(Div, div, DivAssign, div_assign);
impl_fps_binop_conv!(Rem, rem, RemAssign, rem_assign);

impl<T, C> Neg for FormalPowerSeries<T, C>
where
    T: Neg<Output = T>,
{
    type Output = Self;
    fn neg(self) -> Self::Output {
        self.into_iter().map(Neg::neg).collect()
    }
}
impl<T, C> Neg for &FormalPowerSeries<T, C>
where
    T: Clone + Neg<Output = T>,
{
    type Output = FormalPowerSeries<T, C>;
    fn neg(self) -> Self::Output {
        self.clone().neg()
    }
}

impl<T, C> ShrAssign<usize> for FormalPowerSeries<T, C> {
    fn shr_assign(&mut self, rhs: usize) {
        self.data.drain(..rhs.min(self.length()));
    }
}
impl<T, C> ShlAssign<usize> for FormalPowerSeries<T, C>
where
    T: Zero,
{
    fn shl_assign(&mut self, rhs: usize) {
        self.data.extend(std::iter::repeat_with(T::zero).take(rhs));
        self.data.rotate_right(rhs);
    }
}

impl<T, C> Shr<usize> for FormalPowerSeries<T, C> {
    type Output = Self;
    fn shr(mut self, rhs: usize) -> Self::Output {
        self.shr_assign(rhs);
        self
    }
}
impl<T, C> Shl<usize> for FormalPowerSeries<T, C>
where
    T: Zero,
{
    type Output = Self;
    fn shl(mut self, rhs: usize) -> Self::Output {
        self.shl_assign(rhs);
        self
    }
}
impl<T, C> Shr<usize> for &FormalPowerSeries<T, C>
where
    T: Clone,
{
    type Output = FormalPowerSeries<T, C>;
    fn shr(self, rhs: usize) -> Self::Output {
        Self::Output::from_vec(self.data[rhs.min(self.length())..].to_vec())
    }
}
impl<T, C> Shl<usize> for &FormalPowerSeries<T, C>
where
    T: Zero + Clone,
{
    type Output = FormalPowerSeries<T, C>;
    fn shl(self, rhs: usize) -> Self::Output {
        let mut f = Self::Output::zeros(self.length() + rhs);
        for (i, x) in self.iter().cloned().enumerate().rev() {
            f[i + rhs] = x;
        }
        f
    }
}
