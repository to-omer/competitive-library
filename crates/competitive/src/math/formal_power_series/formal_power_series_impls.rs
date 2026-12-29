#[cfg(target_arch = "x86_64")]
use super::super::{SimdBackend, simd_backend};
use super::{
    super::{factorial::progression_products, number_theoretic_transform::apply_chirp},
    sparse::SparseOperation,
    *,
};
use std::{
    iter::repeat_with,
    iter::{FromIterator, once},
    marker::PhantomData,
    ops::{Index, IndexMut, Range},
    slice::{Iter, IterMut},
};

impl<T, C> FormalPowerSeries<T, C> {
    pub fn from_vec(data: Vec<T>) -> Self {
        Self {
            data,
            _marker: PhantomData,
        }
    }
    pub fn length(&self) -> usize {
        self.data.len()
    }
    pub fn truncate(&mut self, deg: usize) {
        self.data.truncate(deg)
    }
    pub fn reversed(mut self) -> Self {
        self.data.reverse();
        self
    }
    pub fn iter(&self) -> Iter<'_, T> {
        self.data.iter()
    }
    pub fn iter_mut(&mut self) -> IterMut<'_, T> {
        self.data.iter_mut()
    }
}

impl<T, C> Clone for FormalPowerSeries<T, C>
where
    T: Clone,
{
    fn clone(&self) -> Self {
        Self::from_vec(self.data.clone())
    }
}
impl<T, C> PartialEq for FormalPowerSeries<T, C>
where
    T: PartialEq,
{
    fn eq(&self, other: &Self) -> bool {
        self.data.eq(&other.data)
    }
}
impl<T, C> Eq for FormalPowerSeries<T, C> where T: PartialEq {}

impl<T, C> FormalPowerSeries<T, C>
where
    T: Zero,
{
    pub fn zeros(deg: usize) -> Self {
        repeat_with(T::zero).take(deg).collect()
    }
    pub fn resize(&mut self, deg: usize) {
        self.data.resize_with(deg, Zero::zero)
    }
    pub fn resized(mut self, deg: usize) -> Self {
        self.resize(deg);
        self
    }
}

impl<T, C> FormalPowerSeries<T, C>
where
    T: Zero + Clone,
{
    pub fn coeff(&self, deg: usize) -> T {
        self.data.get(deg).cloned().unwrap_or_else(T::zero)
    }
}

impl<T, C> FormalPowerSeries<T, C>
where
    T: Zero + PartialEq,
{
    pub fn trim_tail_zeros(&mut self) {
        let mut len = self.length();
        while len > 0 {
            if self.data[len - 1].is_zero() {
                len -= 1;
            } else {
                break;
            }
        }
        self.truncate(len);
    }
    pub fn trimmed(mut self) -> Self {
        self.trim_tail_zeros();
        self
    }
}

impl<T, C> Zero for FormalPowerSeries<T, C> {
    fn zero() -> Self {
        Self::from_vec(Vec::new())
    }
}
impl<T, C> One for FormalPowerSeries<T, C>
where
    T: One,
{
    fn one() -> Self {
        Self::from(T::one())
    }
}

impl<T, C> IntoIterator for FormalPowerSeries<T, C> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.data.into_iter()
    }
}
impl<'a, T, C> IntoIterator for &'a FormalPowerSeries<T, C> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.data.iter()
    }
}
impl<'a, T, C> IntoIterator for &'a mut FormalPowerSeries<T, C> {
    type Item = &'a mut T;
    type IntoIter = IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.data.iter_mut()
    }
}

impl<T, C> FromIterator<T> for FormalPowerSeries<T, C> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::from_vec(iter.into_iter().collect())
    }
}

impl<T, C> Index<usize> for FormalPowerSeries<T, C> {
    type Output = T;
    fn index(&self, index: usize) -> &Self::Output {
        &self.data[index]
    }
}
impl<T, C> IndexMut<usize> for FormalPowerSeries<T, C> {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.data[index]
    }
}

impl<T, C> From<T> for FormalPowerSeries<T, C> {
    fn from(x: T) -> Self {
        once(x).collect()
    }
}
impl<T, C> From<Vec<T>> for FormalPowerSeries<T, C> {
    fn from(data: Vec<T>) -> Self {
        Self::from_vec(data)
    }
}

impl<T, C> FormalPowerSeries<T, C> {
    pub fn prefix_ref(&self, deg: usize) -> Self
    where
        T: Clone,
    {
        if deg < self.length() {
            Self::from_vec(self.data[..deg].to_vec())
        } else {
            self.clone()
        }
    }
    pub fn prefix(mut self, deg: usize) -> Self {
        self.data.truncate(deg);
        self
    }
    pub fn parity_inversion(mut self) -> Self
    where
        T: Clone + Neg<Output = T>,
    {
        self.iter_mut()
            .skip(1)
            .step_by(2)
            .for_each(|x| *x = -x.clone());
        self
    }
    pub fn eval(&self, x: T) -> T
    where
        T: Clone + Zero + Add<Output = T> + Mul<Output = T>,
    {
        self.iter()
            .rev()
            .fold(T::zero(), |sum, a| sum * x.clone() + a.clone())
    }

    /// Full polynomial power by repeated squaring. No division is required.
    pub fn polynomial_pow(&self, rhs: usize) -> Self
    where
        T: Clone + One,
        for<'a> &'a Self: Mul<&'a Self, Output = Self>,
    {
        self.binary_pow(rhs, usize::MAX)
    }

    fn binary_pow(&self, rhs: usize, deg: usize) -> Self
    where
        T: Clone + One,
        for<'a> &'a Self: Mul<&'a Self, Output = Self>,
    {
        if rhs == 0 {
            return Self::one().prefix(deg);
        }
        let truncated;
        let base = if self.length() > deg {
            truncated = self.prefix_ref(deg);
            &truncated
        } else {
            self
        };
        let mut result = base.clone();
        for bit in (0..rhs.ilog2()).rev() {
            result = (&result * &result).prefix(deg);
            if rhs >> bit & 1 != 0 {
                result = (&result * base).prefix(deg);
            }
        }
        result
    }
}

impl<T> FormalPowerSeries<T> {
    pub fn pow(&self, rhs: usize, deg: usize) -> Self
    where
        T: Clone + Zero + One + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        self.binary_pow(rhs, deg).resized(deg)
    }

    pub fn diff(mut self) -> Self
    where
        T: Clone + One + Add<Output = T> + Mul<Output = T>,
    {
        let mut degree = T::one();
        for x in self.iter_mut().skip(1) {
            *x = x.clone() * degree.clone();
            degree = degree + T::one();
        }
        if !self.data.is_empty() {
            self.data.remove(0);
        }
        self
    }

    pub fn integral(mut self) -> Self
    where
        T: Clone + Zero + One + Add<Output = T> + Div<Output = T>,
    {
        let mut degree = T::one();
        for x in &mut self {
            *x = x.clone() / degree.clone();
            degree = degree + T::one();
        }
        self.data.insert(0, T::zero());
        self
    }

    pub fn inv(&self, deg: usize) -> Self
    where
        T: Clone + Zero + One + Sub<Output = T> + Mul<Output = T> + Div<Output = T>,
    {
        Self::one().quotient_prefix(self, deg)
    }

    pub fn quotient_prefix(self, divisor: &Self, n: usize) -> Self
    where
        T: Clone + Zero + Sub<Output = T> + Mul<Output = T> + Div<Output = T>,
    {
        let mut result = self.resized(n);
        for i in 0..n {
            let (known, tail) = result.data.split_at_mut(i);
            for (a, b) in known.iter().rev().zip(divisor.iter().skip(1)) {
                tail[0] = tail[0].clone() - a.clone() * b.clone();
            }
            tail[0] = tail[0].clone() / divisor[0].clone();
        }
        result
    }

    pub fn log(&self, deg: usize) -> Self
    where
        T: Clone
            + Zero
            + One
            + Add<Output = T>
            + Sub<Output = T>
            + Mul<Output = T>
            + Div<Output = T>,
    {
        if deg == 0 {
            return Self::zero();
        }
        self.prefix_ref(deg)
            .diff()
            .quotient_prefix(self, deg - 1)
            .integral()
    }

    pub fn exp(&self, deg: usize) -> Self
    where
        T: Clone + Zero + One + PartialEq + Add<Output = T> + Mul<Output = T> + Div<Output = T>,
    {
        if deg == 0 {
            return Self::zero();
        }
        debug_assert!(self.coeff(0).is_zero());
        let derivative = self.prefix_ref(deg).diff();
        let mut result = Vec::with_capacity(deg);
        result.push(T::one());
        let mut degree = T::one();
        for _ in 1..deg {
            let sum = derivative
                .iter()
                .zip(result.iter().rev())
                .fold(T::zero(), |s, (x, y)| s + x.clone() * y.clone());
            result.push(sum / degree.clone());
            degree = degree + T::one();
        }
        Self::from_vec(result)
    }
}

impl<T, C> FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: ConvolveSteps<T = Vec<T>>,
{
    const INV_DIRECT: usize = if C::CYCLIC { 80 } else { 768 };
    const LOG_DIRECT: usize = if C::CYCLIC { 168 } else { 960 };
    const EXP_DIRECT: usize = if C::CYCLIC { 368 } else { 1584 };
    const POW_DIRECT: usize = if C::CYCLIC { 368 } else { 1408 };
    const SQRT_DIRECT: usize = if C::CYCLIC { 68 } else { 206 };

    pub fn diff(mut self) -> Self {
        Self::multiply_degrees(&mut self.data, 0, T::one());
        if !self.data.is_empty() {
            self.data.remove(0);
        }
        self
    }
    fn multiply_degrees(data: &mut [T], first: usize, scale: T) {
        // SAFETY: simd_backend checks the features enabled by each version.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { Self::multiply_degrees_avx512(data, first, scale) },
            unsafe { Self::multiply_degrees_avx2(data, first, scale) },
            Self::multiply_degrees_inner(data, first, scale)
        )
    }

    crate::avx_helper!(@versions multiply_degrees_avx512, multiply_degrees_avx2;
        (data: &mut [T], first: usize, scale: T) {
            Self::multiply_degrees_inner(data, first, scale)
        }
    );

    #[inline(always)]
    fn multiply_degrees_inner(data: &mut [T], first: usize, scale: T) {
        const WIDTH: usize = 32;
        let mut factors: [_; WIDTH] = std::array::from_fn(|i| T::from(first + i) * &scale);
        let step = T::from(WIDTH) * scale;
        let (rows, tail) = data.as_chunks_mut::<WIDTH>();
        for row in rows {
            for j in 0..WIDTH {
                row[j] *= &factors[j];
                factors[j] += &step;
            }
        }
        for (x, factor) in tail.iter_mut().zip(factors) {
            *x *= factor;
        }
    }

    pub fn integral(mut self) -> Self {
        Self::divide_degrees(&mut self.data, 1);
        self.data.insert(0, T::zero());
        self
    }

    fn divide_degrees(data: &mut [T], first: usize) {
        // SAFETY: simd_backend checks the features enabled by each version.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { Self::divide_degrees_avx512(data, first) },
            unsafe { Self::divide_degrees_avx2(data, first) },
            Self::divide_degrees_inner(data, first)
        )
    }

    crate::avx_helper!(@versions divide_degrees_avx512, divide_degrees_avx2;
        (data: &mut [T], first: usize) {
            Self::divide_degrees_inner(data, first)
        }
    );

    #[inline(always)]
    fn divide_degrees_inner(data: &mut [T], first: usize) {
        if data.is_empty() {
            return;
        }
        const WIDTH: usize = 32;
        let step = T::from(WIDTH);
        let mut factors: [_; WIDTH] = std::array::from_fn(|i| T::from(first + i));
        let mut products: [_; WIDTH] = std::array::from_fn(|_| T::one());
        // Each column stores x_i times the product of its preceding denominators.
        let (rows, tail) = data.as_chunks_mut::<WIDTH>();
        for row in &mut *rows {
            for j in 0..WIDTH {
                row[j] *= &products[j];
                products[j] *= &factors[j];
                factors[j] += &step;
            }
        }
        for (j, x) in tail.iter_mut().enumerate() {
            *x *= &products[j];
            products[j] *= &factors[j];
        }
        let mut total = T::one();
        let mut inverse: [_; WIDTH] = std::array::from_fn(|j| {
            let prefix = total.clone();
            total *= &products[j];
            prefix
        });
        total = T::one() / total;
        for j in (0..WIDTH).rev() {
            inverse[j] *= &total;
            total *= &products[j];
        }
        for (j, x) in tail.iter_mut().enumerate() {
            *x *= &inverse[j];
            inverse[j] *= &factors[j];
        }
        for row in rows.iter_mut().rev() {
            for j in 0..WIDTH {
                factors[j] -= &step;
                row[j] *= &inverse[j];
                inverse[j] *= &factors[j];
            }
        }
    }

    pub fn inv(&self, deg: usize) -> Self {
        if deg == 0 {
            return Self::zero();
        }
        debug_assert!(!self[0].is_zero());
        let initial = || {
            if self[0].is_one() {
                T::one()
            } else {
                T::one() / &self[0]
            }
        };
        if let Some(f) =
            SparseOperation::Inv.coefficients(&self.data, deg, Self::INV_DIRECT, initial)
        {
            return Self::from_vec(f);
        }
        // The final full-length transform can supply the output buffer.
        let size = if C::CYCLIC && deg > 32 {
            (deg - 4).next_power_of_two()
        } else {
            0
        };
        let capacity = if size < deg { deg } else { size / 2 };
        let seed = if C::CYCLIC { 32 } else { 256 };
        let modulus = <T::Base as MIntConvert<usize>>::mod_into();
        let mut f = if modulus < 1 << 30 && deg >= seed {
            let data = &self.data[..seed.min(self.length())];
            Self::from_vec(if C::CYCLIC {
                SparseOperation::Inv.direct::<32>(data, seed, initial(), capacity)
            } else {
                SparseOperation::Inv.direct::<256>(data, seed, initial(), capacity)
            })
        } else {
            let mut f = Vec::with_capacity(capacity);
            f.push(initial());
            Self::from_vec(f)
        };
        let extend = |f: &mut Self, end| {
            for _ in f.length()..end {
                let tot = Self::product_coefficient(&self.data[1..], &f.data);
                f.data.push(-tot * &f[0]);
            }
        };
        extend(&mut f, deg.min(32));
        let mut error = Vec::with_capacity(size);
        let mut prefix = Vec::with_capacity(size);
        let mut i = f.length();
        while i < deg {
            if deg - i <= 4 {
                extend(&mut f, deg);
                break;
            }
            error.clear();
            let end = (i * 2).min(deg);
            error.reserve(2 * i);
            error.extend_from_slice(&self.data[..end.min(self.length())]);
            prefix.reserve(2 * i);
            prefix.extend_from_slice(&f.data);
            let factor = C::transform(prefix, 2 * i);
            let mut error_fft = C::transform(error, 2 * i);
            C::multiply(&mut error_fft, &factor);
            error = C::inverse_transform_high(error_fft, i, end);
            let tail = end - i;
            let size = 2 * tail.next_power_of_two();
            let short = (tail <= i / 2).then(|| C::transform(f.data[..tail].to_vec(), size));
            let mut error_fft = C::transform(error, size);
            C::multiply(&mut error_fft, short.as_ref().unwrap_or(&factor));
            prefix = C::recycle(factor);
            error = C::inverse_transform(error_fft, tail);
            if f.data.capacity() < end && prefix.capacity() >= end {
                prefix.append(&mut f.data);
                std::mem::swap(&mut f.data, &mut prefix);
            }
            f.data.extend(error.drain(..).map(Neg::neg));
            i *= 2;
        }
        f
    }
    pub fn exp(&self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if deg == 0 {
            return Self::zero();
        }
        debug_assert!(self.data.is_empty() || self[0].is_zero());
        if let Some(f) =
            SparseOperation::Exp.coefficients(&self.data, deg, Self::EXP_DIRECT, T::one)
        {
            return Self::from_vec(f);
        }
        if let Some(block) = Self::exp_block::<false>(deg) {
            return Self::exp_or_pow::<false>(&self.data, T::zero(), T::one(), deg, block);
        }
        let mut derivative = self.prefix_ref(deg);
        Self::multiply_degrees(&mut derivative.data, 0, T::one());
        derivative.exp_newton(deg, T::one())
    }

    fn exp_block<const POW: bool>(deg: usize) -> Option<usize> {
        let block = deg.next_power_of_two() / 32;
        #[cfg(target_arch = "x86_64")]
        {
            let wide = is_x86_feature_detected!("avx512f");
            // With few blocks, avoid an extra Newton step unless the tail fits the recurrence.
            let short =
                POW && matches!(block, 2048 | 4096) && deg > 16 * block + 4 && deg <= 20 * block;
            let blocked = wide && (deg <= 1 << 17 || POW && (deg <= 1 << 18 || deg <= 28 * block));
            if !short && C::CYCLIC && is_x86_feature_detected!("avx2") && !blocked {
                return None;
            }
            if wide && (!C::CYCLIC || deg <= 1 << 18) {
                return Some(block * 2);
            }
        }
        Some(block)
    }

    // Recover g from its constant and x g' / g.
    fn exp_newton(self, deg: usize, initial: T) -> Self
    where
        C: NttReuse<T = Vec<T>>,
    {
        let mut derivative = self.data;
        derivative.resize_with(deg, T::zero);
        let mut g = Vec::with_capacity(deg);
        let mut h = Vec::with_capacity(deg.div_ceil(2));
        h.push(T::one() / &initial);
        g.push(initial);
        let capacity = deg.next_power_of_two() / 2;
        let mut inverse = None;
        let mut prefix = Vec::with_capacity(capacity);
        let mut kernel = None;
        let mut work = Vec::with_capacity(capacity);
        while g.len() < deg {
            let m = g.len();
            let mut len = m.min(deg - m);
            if deg - m <= 4 {
                for i in m..deg {
                    let last = Self::product_coefficient(&derivative[1..], &g);
                    g.push(last / T::from(i));
                }
                break;
            }
            if m >= 16 && len > m / 2 && len - m / 2 <= 4 {
                len = m / 2;
            }
            // On the last step, solve in blocks of m/2 with the transforms of
            // g and 1/g from the preceding step. Neither needs extending to 2m.
            let block = if deg <= 2 * m { len.min(m / 2) } else { len };
            let tail = len - block;
            let size = block.next_power_of_two() * 2;
            let mut long = if size == m {
                std::mem::take(&mut prefix)
            } else {
                kernel
                    .take()
                    .map(C::recycle)
                    .unwrap_or_else(|| Vec::with_capacity(capacity))
            };
            long.reserve(size.max(m));
            long.extend_from_slice(&g);
            let (factor, product) = if size > m {
                C::transform_pair(long, m, std::mem::take(&mut prefix))
            } else if size == m {
                (C::transform(long, m), kernel.take().unwrap())
            } else {
                prefix.reserve(size);
                prefix.extend_from_slice(&g[..len]);
                (
                    C::transform(long, m),
                    C::transform(std::mem::take(&mut prefix), size),
                )
            };
            work.clear();
            work.reserve(size.max(m));
            work.extend_from_slice(&derivative[..m]);
            let mut error = C::transform(work, m);
            C::multiply(&mut error, &factor);
            let full;
            let h_fft = if size == m {
                full = (tail > 0).then_some(factor);
                inverse.take().unwrap()
            } else {
                full = None;
                let mut buffer = if size > m
                    && let Some(previous) = inverse.take()
                {
                    let mut residual = factor;
                    C::multiply(&mut residual, &previous);
                    let residual = C::inverse_transform_high(residual, m / 2, m);
                    let mut residual = C::transform(residual, m);
                    C::multiply(&mut residual, &previous);
                    let mut residual = C::inverse_transform(residual, m / 2);
                    h.extend(residual.drain(..).map(Neg::neg));
                    prefix = C::recycle(previous);
                    residual
                } else {
                    C::recycle(factor)
                };
                buffer.reserve(size);
                buffer.extend_from_slice(&h[..len]);
                C::transform(buffer, size)
            };
            let (mut delta, mut high) = if size > m && C::use_block_halving(m) {
                // The length-m cyclic product already gives the even frequencies.
                let mut product = C::double_halved(error);
                C::multiply(&mut product, &h_fft);
                (C::inverse_transform(product, len), Vec::new())
            } else {
                let error = C::inverse_transform(error, len);
                Self::divide_blocks(error, size, full.as_ref(), &h_fft, &mut h)
            };
            // After division by g, the wrapped x g' is just the known prefix of x g'/g.
            for (start, part) in [(0, &mut delta), (block, &mut high)] {
                for ((x, high), low) in part
                    .iter_mut()
                    .zip(&derivative[m + start..])
                    .zip(&derivative[start..])
                {
                    *x += high;
                    *x -= low;
                }
                Self::divide_degrees(part, m + start);
            }
            let mut delta = C::transform(delta, size);
            if let Some(mut cyclic) = full {
                C::multiply(&mut cyclic, &delta);
                let cyclic = C::inverse_transform_high(cyclic, block, len);
                high = Self::multiply_block(high, size, &product, &g);
                for (x, y) in high.iter_mut().zip(&cyclic) {
                    *x += y;
                }
            }
            C::multiply(&mut delta, &product);
            work = C::inverse_transform(delta, block);
            g.extend_from_slice(&work);
            g.append(&mut high);
            kernel = Some(product);
            inverse = Some(h_fft);
        }
        Self::from_vec(g)
    }

    // Solve g * delta = error in at most two blocks using the transform of
    // 1/g modulo x^(size/2). A two-block solve can consume the coefficients of 1/g.
    fn divide_blocks(
        mut error: Vec<T>,
        size: usize,
        full: Option<&C::F>,
        inverse: &C::F,
        h: &mut Vec<T>,
    ) -> (Vec<T>, Vec<T>) {
        let block = size / 2;
        let Some(factor) = full else {
            return (Self::multiply_block(error, size, inverse, h), Vec::new());
        };
        // Only a short tail needs a new transform of the inverse.
        let mut work = if error.len() - block > block / 2 {
            std::mem::take(h)
        } else {
            Vec::new()
        };
        work.clear();
        work.reserve(size);
        work.extend_from_slice(&error[..block]);
        let low = Self::multiply_block(work, size, inverse, h);
        error[..block].clone_from_slice(&low);
        let mut residual = C::transform(low, size);
        C::multiply(&mut residual, factor);
        let work = Self::high_residual(residual, &error[block..], block);
        error.truncate(block);
        (error, Self::multiply_block(work, size, inverse, h))
    }

    // The cyclic product can only wrap below the requested high block.
    fn high_residual(product: C::F, rhs: &[T], block: usize) -> Vec<T> {
        let mut work = C::inverse_transform_high(product, block, block + rhs.len());
        for (x, y) in work.iter_mut().zip(rhs) {
            *x = y.clone() - &*x;
        }
        work
    }

    fn multiply_block(values: Vec<T>, size: usize, factor: &C::F, coefficients: &[T]) -> Vec<T> {
        let len = values.len();
        let n = len.next_power_of_two() * 2;
        let mut values = C::transform(values, n);
        if n == size {
            C::multiply(&mut values, factor);
        } else {
            C::multiply(&mut values, &C::transform(coefficients[..len].to_vec(), n));
        }
        C::inverse_transform(values, len)
    }

    fn sum_products(f: &[C::F], g: &[C::F], len: usize) -> Vec<T>
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let chunk = C::max_product_sum_count(&f[0]);
        f.rchunks(chunk)
            .zip(g.chunks(chunk))
            .map(|(f, g)| {
                let mut sum = f[f.len() - 1].clone();
                C::multiply_prefix(&mut sum, &g[0]);
                for (f, g) in f.iter().rev().skip(1).zip(&g[1..]) {
                    C::multiply_add(&mut sum, f, g);
                }
                C::inverse_transform_ntt(sum, len)
            })
            .reduce(|mut sum, part| {
                for (sum, value) in sum.iter_mut().zip(part) {
                    *sum += value;
                }
                sum
            })
            .unwrap()
    }

    fn exp_or_pow<const POW: bool>(
        data: &[T],
        power: T,
        initial: T,
        deg: usize,
        block: usize,
    ) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if deg == 1 {
            return Self::from(initial);
        }
        let prefix = Self::from_vec(data[..block.min(data.len())].to_vec());
        let logarithm = POW.then(|| prefix.log(block) * &power);
        let mut kernel = logarithm.as_ref().unwrap_or(&prefix).exp(block);
        let kernel_inverse = if POW {
            kernel *= initial;
            (prefix * &kernel).inv(block)
        } else {
            kernel.inv(block)
        };
        let mut result = kernel.data;
        let kernel_inverse = C::transform(kernel_inverse.data, block * 2);
        let kernel = C::transform(result.clone(), block * 2);
        let blocks = deg.div_ceil(block);
        let mut derivative_ffts = Vec::with_capacity(blocks - 1);
        let mut polynomial_ffts = Vec::with_capacity(if POW { blocks - 1 } else { 0 });
        let mut derivative = data[..deg.min(data.len())].to_vec();
        let scale = if POW { power + T::one() } else { T::one() };
        Self::multiply_degrees(&mut derivative, 0, scale);
        result.reserve(deg - block);
        let mut result_ffts = Vec::with_capacity(blocks - 1);
        for q in 1..blocks {
            let window = |data: &[T]| {
                let mut values = vec![T::zero(); block * 2];
                for (i, dst) in values.chunks_mut(block).enumerate() {
                    let start = (q - i) * block;
                    let end = (start + block).min(deg).min(data.len());
                    if start < end {
                        dst[..end - start].clone_from_slice(&data[start..end]);
                    }
                }
                values
            };
            if POW {
                polynomial_ffts.push(C::transform_ntt(window(data), block * 2));
            }
            derivative_ffts.push(C::transform_ntt(window(&derivative), block * 2));
            result_ffts.push(C::transform_ntt(
                result[(q - 1) * block..q * block].to_vec(),
                block * 2,
            ));
            let len = block.min(deg - q * block);
            let mut values = Self::sum_products(&derivative_ffts, &result_ffts, len);
            if POW {
                let mut product = Self::sum_products(&polynomial_ffts, &result_ffts, len);
                // f g' = rhs f' g, so the residual is (rhs + 1) x f' g - x (f g)'.
                Self::multiply_degrees(&mut product, q * block, T::one());
                for (value, p) in values.iter_mut().zip(product) {
                    *value -= p;
                }
            }
            let mut values = C::transform(values, block * 2);
            C::multiply(&mut values, &kernel_inverse);
            let mut values = C::inverse_transform(values, len);
            Self::divide_degrees(&mut values, q * block);
            let mut values = C::transform(values, block * 2);
            C::multiply(&mut values, &kernel);
            result.extend(C::inverse_transform(values, len));
        }
        Self::from_vec(result)
    }

    pub fn log(&self, deg: usize) -> Self {
        if deg == 0 {
            return Self::zero();
        }
        debug_assert!(!self[0].is_zero());
        if deg == 1 {
            return Self::zeros(1);
        }
        if let Some(f) =
            SparseOperation::Log.coefficients(&self.data, deg, Self::LOG_DIRECT, T::zero)
        {
            return Self::from_vec(f);
        }
        let mut derivative = Self::from_vec(Vec::with_capacity(deg));
        derivative
            .data
            .extend_from_slice(&self.data[1..deg.min(self.length())]);
        Self::multiply_degrees(&mut derivative.data, 1, T::one());
        derivative.quotient_prefix(self, deg - 1).integral()
    }

    pub fn quotient_prefix(self, divisor: &Self, n: usize) -> Self {
        let direct = !C::CYCLIC && n > 64 && divisor.length() <= 24;
        if direct || n > C::MAX_CYCLIC_LEN {
            let mut result = self.resized(n);
            if !direct && n > 64 && n.div_ceil(8).max(divisor.length() - 1) <= C::MAX_CYCLIC_LEN {
                result.divide_short(divisor, n);
            } else {
                Self::finish_quotient(&mut result.data, divisor, 0);
            }
            return result;
        }
        if n <= 64 {
            return (divisor.inv(n) * self).prefix(n);
        }
        let half = n.next_power_of_two() / 2;
        if C::CYCLIC
            && divisor.length() <= half + 1
            && (n > half + 4 || half >= 8192 && divisor.length() <= half / 2 + 1)
        {
            let mut result = self.resized(n);
            result.divide_short(divisor, n);
            return result;
        }
        // Three long blocks, or four at larger sizes, amortize the overlapping
        // divisor transforms. Shorter tails use a smaller correction below.
        let three = n > half + half / 4 && n <= half + half / 2;
        let four = half >= 1 << 18 && n > half + half / 2 + half / 4;
        if C::CYCLIC && half >= 1 << 17 && (three || four) && C::max_interleaved_width() != 0 {
            let mut result = self.resized(n);
            result.divide_windows(divisor, half / 2);
            return result;
        }
        let block = if n - half <= half / 2 + half / 8 {
            half / 2
        } else {
            half
        };
        let split = n > 3 * block + 4;
        let short = C::CYCLIC && n > 2 * block + 4 && n <= 2 * block + block / 2;
        let mut result = self.data;
        result.resize_with(n, T::zero);
        // The known low product cancels the wrap in the last cyclic correction.
        if short {
            let (low, high) = result.split_at_mut(2 * block);
            for (x, y) in high.iter_mut().zip(low) {
                *x += &*y;
            }
        }
        let mut factor = None;
        let mut h = divisor.inv(block).data;
        let last = (n - 1) % block + 1;
        let inverse = if last > 4 && last <= block / 2 {
            C::transform(h.clone(), block * 2)
        } else {
            C::transform(std::mem::take(&mut h), block * 2)
        };
        let mut prefix = Vec::with_capacity(2 * block);
        prefix.extend_from_slice(&result[..block]);
        let mut quotient = C::transform(prefix, block * 2);
        C::multiply(&mut quotient, &inverse);
        let mut prefix = C::inverse_transform(quotient, block);
        result[..block].clone_from_slice(&prefix);
        prefix.clear();
        let mut buffer = Vec::new();
        let mut i = block;
        while i < n {
            let end = if split && i == 2 * block {
                n
            } else {
                (i + block).min(n)
            };
            let tail = end - i;
            if tail <= 4 {
                Self::finish_quotient(&mut result, divisor, i);
                break;
            }
            if short && i == 2 * block {
                prefix.extend_from_slice(&result[..i]);
                let mut q = C::transform(prefix, i);
                C::multiply(&mut q, factor.as_ref().unwrap());
                let mut error = C::inverse_transform(q, tail);
                for (x, y) in error.iter_mut().zip(&result[i..]) {
                    *x = y.clone() - &*x;
                }
                if i < divisor.length() {
                    let extra = C::convolve(
                        result[..tail].to_vec(),
                        divisor.data[i..end.min(divisor.length())].to_vec(),
                    );
                    for (x, y) in error.iter_mut().zip(extra) {
                        *x -= y;
                    }
                }
                result[i..].clone_from_slice(&Self::multiply_block(error, 2 * block, &inverse, &h));
                break;
            }
            prefix.reserve(i * 2);
            prefix.extend_from_slice(&result[..i]);
            buffer.reserve(i * 2);
            buffer.extend_from_slice(&divisor.data[..end.min(divisor.length())]);
            let mut quotient = C::transform(std::mem::take(&mut prefix), i * 2);
            let mut d = C::transform(buffer, i * 2);
            if (split || short) && i == block {
                C::multiply(&mut quotient, &d);
                factor = Some(d);
            } else {
                C::multiply(&mut d, &quotient);
                prefix = C::recycle(quotient);
                quotient = d;
            }
            let error = Self::high_residual(quotient, &result[i..end], i);
            let full = if tail > block { factor.as_ref() } else { None };
            let (low, high) = Self::divide_blocks(error, 2 * block, full, &inverse, &mut h);
            let mid = i + low.len();
            result[i..mid].clone_from_slice(&low);
            result[mid..end].clone_from_slice(&high);
            buffer = low;
            buffer.clear();
            i = end;
        }
        Self::from_vec(result)
    }

    /// Unlike long division without transforms, trims trailing zeros
    /// from both inputs and the remainder.
    pub fn div_rem(mut self, mut rhs: Self) -> (Self, Self) {
        self.trim_tail_zeros();
        rhs.trim_tail_zeros();
        if self.length() < rhs.length() {
            return (Self::zero(), self);
        }
        let len = rhs.length() - 1;
        let n = self.length() - len;
        let half = n.next_power_of_two() / 2;
        // Just above a power of two, both the inverse and the cyclic product
        // can use the shorter transform if the overlap is small.
        let short = n <= half + half / 4 && self.length() <= 2 * half + half / 2;
        let paired = len <= half || !short && (half < 1 << 17 || n > half + half / 2 + 4);
        if C::CYCLIC
            && n > 64
            && self.length() <= 4 * half
            && paired
            && len.min(n).max(n.div_ceil(8)) <= C::MAX_CYCLIC_LEN
        {
            self.data.reverse();
            self.divide_short(&rhs.reversed(), n);
            let mut rem = Self::from_vec(self.data.split_off(n)).reversed();
            rem.trim_tail_zeros();
            return (self.reversed(), rem);
        }
        let size = if n <= 64 {
            len.next_power_of_two()
        } else {
            let m = self.length().next_power_of_two() / 2;
            if short || len <= m && self.length() - m <= m / 32 {
                m / 2
            } else {
                m
            }
        };
        let offset = len.saturating_sub(size);
        let fold =
            C::CYCLIC && size >= 64 && size <= C::MAX_CYCLIC_LEN && len + len.min(n) > size + 2;
        let high = Self::from_vec(self.data.split_off(len));
        if fold {
            // Reduce the numerator from degree offset modulo x^size - 1.
            for chunk in high.data[size.saturating_sub(len)..].chunks(size) {
                for (x, y) in self.data[offset..].iter_mut().zip(chunk) {
                    *x += y;
                }
            }
        }
        let divisor = rhs.iter().rev().take(n).cloned().collect();
        let div = high.reversed().quotient_prefix(&divisor, n).reversed();
        if fold {
            let mut q = divisor.data;
            q.clear();
            q.reserve(size);
            q.extend_from_slice(&div.data[..size.min(n)]);
            for chunk in div.data[size.min(n)..].chunks(size) {
                for (x, y) in q.iter_mut().zip(chunk) {
                    *x += y;
                }
            }
            let q = C::transform(q, size);
            if len >= size {
                let top = rhs.data.pop().unwrap();
                rhs[offset] += top;
            }
            if offset > 0 {
                let mut upper = rhs.data.split_off(offset);
                if n > size || offset <= size / 4 {
                    // The low offset terms wrap onto the last offset terms.
                    // Compute them separately to undo that overlap.
                    for (x, y) in upper[size - offset..].iter_mut().zip(&rhs.data) {
                        *x += y;
                    }
                    let low = C::convolve(rhs.data, div.prefix_ref(offset).data);
                    let (first, last) = self.data.split_at_mut(size);
                    for ((x, y), v) in first.iter_mut().zip(last).zip(low) {
                        *x -= &v;
                        *y += v;
                    }
                } else {
                    // Reuse the transformed quotient for the low product. Move
                    // its wrapped tail from the first coefficients back to degree size.
                    let count = offset + n - 1;
                    if count > size {
                        let extra = count - size;
                        let top = C::convolve(
                            rhs.data[offset - extra..].to_vec(),
                            div.data[n - extra..].to_vec(),
                        );
                        let (first, last) = self.data.split_at_mut(size);
                        for ((x, y), v) in first.iter_mut().zip(last).zip(&top[extra - 1..]) {
                            *x += v;
                            *y -= v;
                        }
                    }
                    let mut low = C::transform(rhs.data, size);
                    C::multiply(&mut low, &q);
                    let low = C::inverse_transform(low, count.min(size));
                    for (x, y) in self.iter_mut().zip(low) {
                        *x -= y;
                    }
                }
                rhs.data = upper;
            }
            let mut product = C::transform(rhs.data, size);
            C::multiply(&mut product, &q);
            let product = C::inverse_transform(product, len - offset);
            for (x, y) in self.data[offset..].iter_mut().zip(product) {
                *x -= y;
            }
        } else {
            rhs.truncate(len);
            self -= (div.prefix_ref(len) * rhs).prefix(len);
        }
        self.trim_tail_zeros();
        (div, self)
    }

    // The contribution of quotient block i to block j > i is the high half
    // of its product with the divisor window starting at block j - i - 1.
    fn divide_windows(&mut self, divisor: &Self, block: usize) {
        let n = self.length();
        let size = 2 * block;
        let mut h = divisor.inv(block).data;
        h.reserve(block);
        let inverse = C::transform(h, size);
        let solve = |i: usize, data: &mut [T], mut work: Vec<T>| {
            let dst = &mut data[i..(i + block).min(n)];
            if i != 0 {
                C::transform_interleaved(&mut work, 1, true);
                for (x, y) in dst.iter_mut().zip(&work[block..]) {
                    *x -= y;
                }
                work.clear();
            }
            work.extend_from_slice(dst);
            let mut q = C::transform(work, size);
            C::multiply(&mut q, &inverse);
            let mut q = C::inverse_transform(q, dst.len());
            dst.clone_from_slice(&q);
            if i + block < n {
                q.resize(size, T::zero());
                C::transform_interleaved(&mut q, 1, false);
            }
            q
        };
        let window = |start: usize| {
            let mut a = Vec::with_capacity(size);
            a.extend_from_slice(&divisor.data[start..(start + size).min(n).min(divisor.length())]);
            a.resize(size, T::zero());
            C::transform_interleaved(&mut a, 1, false);
            a
        };
        let low = window(0);
        let mut first = solve(0, &mut self.data, Vec::with_capacity(size));
        let mut carry = first.clone();
        C::multiply_interleaved(&mut carry, &low, 1);
        let mut second = solve(block, &mut self.data, carry);
        let mut middle = window(block);
        let mut last = size;
        if n > 3 * block {
            let mut high = window(size);
            C::multiply_interleaved(&mut high, &first, 1);
            C::multiply_interleaved(&mut first, &middle, 1);
            C::multiply_interleaved(&mut middle, &second, 1);
            C::multiply_interleaved(&mut second, &low, 1);
            for (x, y) in second.iter_mut().zip(first) {
                *x += y;
            }
            for (x, y) in high.iter_mut().zip(middle) {
                *x += y;
            }
            first = high;
            second = solve(size, &mut self.data, second);
            last += block;
        } else {
            C::multiply_interleaved(&mut first, &middle, 1);
        }
        C::multiply_interleaved(&mut second, &low, 1);
        for (x, y) in second.iter_mut().zip(first) {
            *x += y;
        }
        solve(last, &mut self.data, second);
    }

    fn finish_quotient(data: &mut [T], divisor: &Self, start: usize) {
        let inverse = T::one() / divisor[0].clone();
        for i in start..data.len() {
            let value = data[i].clone() - Self::product_coefficient(&divisor.data[1..], &data[..i]);
            data[i] = value * &inverse;
        }
    }

    // data initially holds the numerator, followed by any terms needed for the
    // remainder. Replace the first n entries with the quotient, in pairs of blocks.
    fn divide_short(&mut self, divisor: &Self, n: usize) {
        let degree = divisor.length() - 1;
        let size = degree
            .min(n)
            .next_power_of_two()
            .max(n.next_power_of_two() / 8);
        let block = size / 2;
        let mut factor = Vec::with_capacity(size);
        factor.extend_from_slice(&divisor.data[..size.min(degree + 1)]);
        if degree == size {
            factor[0] += &divisor[size];
        }
        let factor = C::transform(factor, size);
        let h = divisor.inv(block).data;
        let last = (n - 1) % block + 1;
        let short = if last <= block / 2 {
            h[..last].to_vec()
        } else {
            Vec::new()
        };
        let inverse = C::transform(h, size);
        let mut work = Vec::with_capacity(size);
        for first in (0..n).step_by(size) {
            let len = size.min(n - first);
            let (current, rest) = self.data[first..].split_at_mut(len);
            let count = degree.min(size).min(rest.len());
            let (next, more) = rest.split_at_mut(count);
            if len <= 2 {
                Self::finish_quotient(current, divisor, 0);
                for (i, q) in current.iter().rev().enumerate() {
                    for (x, d) in next.iter_mut().zip(divisor.iter().skip(i + 1)) {
                        *x -= q.clone() * d;
                    }
                }
                break;
            }
            // The low len coefficients of divisor * quotient are known. Add
            // them before subtracting the cyclic product where it wraps.
            for (x, y) in next.iter_mut().skip(size - len).zip(&*current) {
                *x += y;
            }
            let (low, high) = current.split_at_mut(block.min(len));
            work.extend_from_slice(low);
            work = Self::multiply_block(work, size, &inverse, &short);
            low.clone_from_slice(&work);
            if high.len() > 8 {
                let mut product = C::transform(work, size);
                C::multiply(&mut product, &factor);
                work = Self::high_residual(product, high, block);
                work = Self::multiply_block(work, size, &inverse, &short);
                high.clone_from_slice(&work);
            } else if !high.is_empty() {
                Self::finish_quotient(current, divisor, block);
            }
            work.clear();
            if !next.is_empty() {
                work.extend_from_slice(current);
                let mut product = C::transform(work, size);
                if degree > size {
                    // The quotient fits in one pair. Its product with the remaining
                    // divisor coefficients has length n + degree - size <= size.
                    let mut extra = Vec::with_capacity(size);
                    extra.extend_from_slice(&divisor.data[size..]);
                    let mut high = C::transform(extra, size);
                    C::multiply(&mut high, &product);
                    let high = C::inverse_transform(high, n + degree - size);
                    for (x, y) in next[size - n..].iter_mut().chain(more).zip(high) {
                        *x -= y;
                    }
                }
                C::multiply(&mut product, &factor);
                work = C::inverse_transform(product, size);
                let (left, right) = next.split_at_mut((size - len).min(count));
                for (x, y) in left.iter_mut().zip(&work[len..]) {
                    *x -= y;
                }
                for (x, y) in right.iter_mut().zip(&work) {
                    *x -= y;
                }
                work.clear();
            }
        }
    }
    pub fn pow(&self, rhs: usize, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if rhs == 0 {
            return Self::from_vec(
                once(T::one())
                    .chain(repeat_with(T::zero))
                    .take(deg)
                    .collect(),
            );
        }
        if rhs == 1 {
            return self.prefix_ref(deg).resized(deg);
        }
        if let Some(k) = self
            .iter()
            .take(deg.div_ceil(rhs))
            .position(|x| !x.is_zero())
        {
            let deg = deg - k * rhs;
            let initial = if self[k].is_one() {
                T::one()
            } else {
                self[k].clone().pow(rhs)
            };
            let f = self.pow_with_constant(k, rhs, deg, initial);
            if k == 0 { f } else { f << (k * rhs) }
        } else {
            Self::zeros(deg)
        }
    }
    fn pow_with_constant(&self, start: usize, rhs: usize, deg: usize, initial: T) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let data = &self.data[start..(start + deg).min(self.length())];
        let power = T::from(rhs);
        if let Some(f) =
            SparseOperation::Pow(power.clone())
                .coefficients(data, deg, Self::POW_DIRECT, || initial.clone())
        {
            return Self::from_vec(f);
        }
        if (2..=4).contains(&rhs) {
            let f = Self::from_vec(data.to_vec()) / &data[0];
            let squared = (&f * &f).prefix(deg);
            let f = match rhs {
                2 => squared,
                3 => (squared * f).prefix(deg),
                _ => (&squared * &squared).prefix(deg),
            };
            return f.resized(deg) * initial;
        }
        if let Some(block) = Self::exp_block::<true>(deg) {
            return Self::exp_or_pow::<true>(data, power, initial, deg, block);
        }
        let mut derivative = Self::from_vec(data.to_vec());
        let f = if start == 0 {
            self
        } else {
            &derivative.clone()
        };
        Self::multiply_degrees(&mut derivative.data, 0, power);
        derivative.quotient_prefix(f, deg).exp_newton(deg, initial)
    }
    // Coefficient of degree b.len() - 1, or zero for an empty slice.
    fn product_coefficient(a: &[T], b: &[T]) -> T {
        const WIDTH: usize = 16;
        let mut sums: [T; WIDTH] = std::array::from_fn(|_| T::zero());
        let (left, _) = a.as_chunks::<WIDTH>();
        let (_, right) = b.as_rchunks::<WIDTH>();
        for (x, y) in left.iter().zip(right.iter().rev()) {
            for j in 0..WIDTH {
                sums[j] += x[j].clone() * &y[WIDTH - 1 - j];
            }
        }
        let mut sum = T::zero();
        for x in sums {
            sum += x;
        }
        let n = a.len().min(b.len());
        for i in n / WIDTH * WIDTH..n {
            sum += a[i].clone() * &b[b.len() - 1 - i];
        }
        sum
    }

    /// Solves $X Q F'=(\alpha P' Q + \beta P Q') F$ with $F(0)=Q(0)=X(0)=1$
    /// in time linear in `deg` times the number of nonzero input coefficients.
    pub fn solve_sparse_differential_equation(
        p: &Self,
        q: &Self,
        x: &Self,
        alpha: T,
        beta: T,
        deg: usize,
    ) -> Self {
        if deg == 0 {
            return Self::zero();
        }
        assert!(q.coeff(0).is_one());
        assert!(x.coeff(0).is_one());
        let modulus = <T::Base as MIntConvert<usize>>::mod_into() as u64;
        let inputs = [p, q, x];
        let scales = [alpha, beta];
        if modulus < 1 << 30 {
            Self::solve_sparse_coefficients(
                inputs,
                scales,
                deg,
                |v| v.clone().into() as u32,
                |sum: u64, &a, &b| sum + a as u64 * b as u64,
                // Adding up to two products below m² to a value below 2^33 m fits in u64.
                |s| s.min(s.wrapping_sub(modulus << 33)),
                |s| T::from((s % modulus) as usize),
            )
        } else {
            Self::solve_sparse_coefficients(
                inputs,
                scales,
                deg,
                T::clone,
                |s: T, a, b| s + a.clone() * b,
                |s| s,
                |s| s,
            )
        }
    }

    fn solve_sparse_coefficients<V, S>(
        [p, q, x]: [&Self; 3],
        [alpha, beta]: [T; 2],
        deg: usize,
        pack: impl Fn(&T) -> V,
        add: impl Fn(S, &V, &V) -> S,
        reduce: impl Fn(S) -> S,
        finish: impl Fn(S) -> T,
    ) -> Self
    where
        S: Zero,
    {
        let constant = pack(&p.coeff(0));
        let weights = |series: &Self, scale: T| -> Vec<_> {
            series
                .iter()
                .take(deg)
                .enumerate()
                .skip(1)
                .filter(|(_, a)| !a.is_zero())
                .map(|(j, a)| (j, pack(a), pack(&(T::from(j) * a * &scale))))
                .collect()
        };
        let p = weights(p, alpha);
        let q = weights(q, T::one());
        let x: Vec<_> = x
            .iter()
            .take(deg)
            .enumerate()
            .skip(1)
            .filter(|(_, a)| !a.is_zero())
            .map(|(j, a)| (j, pack(&-a.clone())))
            .collect();
        let table = T::memorized_factorial(deg - 1);
        let mut out = Vec::with_capacity(deg);
        out.push(T::one());
        let mut rows = Vec::with_capacity(deg);
        // Row i holds the coefficients of F, QF, beta xQ'F and xQF'.
        rows.push([
            pack(&T::one()),
            pack(&T::one()),
            pack(&T::zero()),
            pack(&T::zero()),
        ]);
        for i in 1..deg {
            let mut tail = S::zero();
            let mut derivative = S::zero();
            for (j, a, da) in &q {
                if *j > i {
                    break;
                }
                let v = &rows[i - j][0];
                tail = reduce(add(tail, v, a));
                derivative = reduce(add(derivative, v, da));
            }
            let derivative = finish(derivative);
            let dq_f = pack(&(beta.clone() * &derivative));
            let mut value = add(S::zero(), &constant, &dq_f);
            for (j, a, da) in &p {
                if *j > i {
                    break;
                }
                let row = &rows[i - j];
                value = reduce(add(add(value, &row[1], da), &row[2], a));
            }
            for (j, a) in &x {
                if *j >= i {
                    break;
                }
                value = reduce(add(value, &rows[i - j][3], a));
            }
            let q_df = finish(value);
            let qf = (q_df.clone() + derivative) * T::memorized_inv(&table, i);
            let coefficient = qf.clone() - finish(tail);
            rows.push([pack(&coefficient), pack(&qf), dq_f, pack(&q_df)]);
            out.push(coefficient);
        }
        Self::from_vec(out)
    }

    /// P^exp_p * Q^exp_q
    pub fn mul_of_pow_sparse(&self, q: &Self, exp_p: isize, exp_q: isize, deg: usize) -> Self
    where
        T: From<isize>,
    {
        if deg == 0 {
            return Self::zero();
        }
        if exp_p == 0 && exp_q == 0 {
            return Self::from_vec(
                once(T::one())
                    .chain(repeat_with(T::zero))
                    .take(deg)
                    .collect(),
            );
        }
        if exp_p != 0 && self.iter().all(|x| x.is_zero()) {
            assert!(exp_p > 0);
            return Self::zeros(deg);
        }
        if exp_q != 0 && q.iter().all(|x| x.is_zero()) {
            assert!(exp_q > 0);
            return Self::zeros(deg);
        }

        let normalize = |f: &Self, exp: isize| {
            if exp == 0 {
                return (0usize, T::one(), Self::from_vec(vec![T::one()]));
            }
            let k = f.iter().position(|value| !value.is_zero()).unwrap();
            assert!(
                exp >= 0 || k == 0,
                "Negative exponent with zero constant term"
            );
            let c = f[k].clone();
            let f = (f >> k) / &c;
            (k, c, f)
        };
        let (sp, cp, mut p) = normalize(self, exp_p);
        let (sq, cq, mut q) = normalize(q, exp_q);

        let shift = exp_p
            .saturating_mul(sp as _)
            .saturating_add(exp_q.saturating_mul(sq as _)) as usize;
        if shift >= deg {
            return Self::zeros(deg);
        }
        p.truncate(deg - shift);
        q.truncate(deg - shift);

        let mut f = Self::solve_sparse_differential_equation(
            &p,
            &q,
            &p,
            T::from(exp_p),
            T::from(exp_q),
            deg - shift,
        );
        f *= cp.signed_pow(exp_p) * cq.signed_pow(exp_q);
        if shift > 0 {
            f <<= shift;
        }
        f.prefix(deg)
    }

    /// exp(P/Q)
    pub fn exp_of_div_sparse(&self, q: &Self, deg: usize) -> Self {
        if deg == 0 {
            return Self::zero();
        }
        let shift_q = q
            .iter()
            .position(|value| !value.is_zero())
            .expect("Zero denominator");
        let shift_p = self.iter().position(|value| !value.is_zero()).unwrap_or(!0);
        assert!(shift_p > shift_q);

        let mut p = self >> shift_q;
        let mut q = q >> shift_q;
        assert!(!q.coeff(0).is_zero());

        let c = q[0].clone();
        p /= c.clone();
        q /= c;

        Self::solve_sparse_differential_equation(&p, &q, &q, T::one(), -T::one(), deg)
    }
}

impl<T, C> FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficientSqrt,
    C: ConvolveSteps<T = Vec<T>>,
{
    pub fn sqrt(&self, deg: usize) -> Option<Self> {
        let Some(k) = self.iter().position(|x| !x.is_zero()) else {
            return Some(Self::zeros(deg));
        };
        if k % 2 != 0 {
            return None;
        }
        let shift = k / 2;
        if shift >= deg && shift > 0 {
            return Some(Self::zeros(deg));
        }
        let f = Self::sqrt_unit(&self.data[k..], deg - shift, deg)?;
        if shift == 0 {
            Some(f)
        } else {
            Some(f << shift)
        }
    }

    fn sqrt_unit(data: &[T], deg: usize, capacity: usize) -> Option<Self> {
        let coeff = |i: usize| data.get(i).cloned().unwrap_or_else(T::zero);
        let s = data[0].sqrt_coefficient()?;
        if deg <= 1 {
            return Some(Self::from(s).prefix(deg));
        }
        let inv2 = T::one() / (T::one() + T::one());
        let direct = deg <= Self::SQRT_DIRECT;
        if !direct
            && let Some(f) =
                SparseOperation::Pow(inv2.clone()).coefficients(data, deg, 0, || s.clone())
        {
            return Some(Self::from_vec(f));
        }
        let half = if s.is_one() {
            inv2.clone()
        } else {
            inv2.clone() / &s
        };
        let mut f = Self::from_vec(Vec::with_capacity(capacity));
        f.data.push(s);
        let extend = |f: &mut Self, end| {
            for i in f.length()..end {
                let mut sum = T::zero();
                for j in 1..i.div_ceil(2) {
                    sum += f[j].clone() * &f[i - j];
                }
                sum += sum.clone();
                if i % 2 == 0 {
                    sum += f[i / 2].clone() * &f[i / 2];
                }
                f.data.push((coeff(i) - sum) * &half);
            }
        };
        if direct {
            extend(&mut f, deg);
            return Some(f);
        }
        extend(&mut f, 32);
        let mut inverse = f.inv(f.length());
        let mut i = f.length();
        let cap = if C::CYCLIC {
            (deg - 4).next_power_of_two() / 2
        } else {
            0
        };
        inverse.data.reserve((cap / 2).saturating_sub(i));
        let mut buffer = Vec::with_capacity(cap);
        let mut scratch = Vec::with_capacity(cap);
        let mut residual = None;
        while i < deg {
            if deg - i <= 4 {
                extend(&mut f, deg);
                break;
            }
            let len = (i * 2).min(deg);
            let tail = len - i;
            let size = 2 * tail.next_power_of_two();
            buffer.reserve(size);
            buffer.extend_from_slice(&inverse.data[..tail]);
            let factor = C::transform(std::mem::take(&mut buffer), size);
            let mut error = residual.take().unwrap_or_else(|| {
                ((Self::from_vec(data[..len.min(data.len())].to_vec()) - &f * &f) >> i)
                    .prefix(tail)
                    .data
            });
            error.reserve(cap.saturating_sub(error.len()));
            let mut error_fft = C::transform(error, size);
            C::multiply(&mut error_fft, &factor);
            let mut delta = C::inverse_transform(error_fft, tail);
            f.data.extend(delta.drain(..).map(|x| x * &inv2));
            if i * 2 + 4 < deg {
                delta.extend_from_slice(&f.data);
                let mut error_fft = if C::CYCLIC {
                    let (transform, mut product) =
                        C::transform_and_square(delta, i * 2, std::mem::take(&mut scratch));
                    product.truncate(deg - 2 * i);
                    // The cyclic square folds its high half into the known low half.
                    let end = (2 * i + product.len()).min(data.len());
                    let tail = &data[(2 * i).min(data.len())..end];
                    let (head, last) = product.split_at_mut(tail.len());
                    for ((x, low), high) in head.iter_mut().zip(data).zip(tail) {
                        *x = low.clone() + high - &*x;
                    }
                    for (j, x) in last.iter_mut().enumerate() {
                        *x = coeff(j + tail.len()) - &*x;
                    }
                    if deg <= 4 * i {
                        let full = (product.len() > i).then_some(&transform);
                        let (low, high) =
                            Self::divide_blocks(product, 2 * i, full, &factor, &mut inverse.data);
                        for part in [low, high] {
                            f.data.extend(part.into_iter().map(|x| x * &inv2));
                        }
                        break;
                    }
                    residual = Some(product);
                    transform
                } else {
                    C::transform(delta, i * 2)
                };
                C::multiply(&mut error_fft, &factor);
                let error = C::inverse_transform_high(error_fft, i, i * 2);
                let mut error_fft = C::transform(error, i * 2);
                C::multiply(&mut error_fft, &factor);
                scratch = C::recycle(factor);
                buffer = C::inverse_transform(error_fft, i);
                inverse.data.extend(buffer.drain(..).map(Neg::neg));
            }
            i *= 2;
        }
        f.truncate(deg);
        Some(f)
    }
}

impl<T, C> FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: ConvolveSteps<T = Vec<T>>,
{
    /// Subset sums below `deg` from item multiplicities.
    pub fn count_subset_sum(&self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        self.count_sums::<false>(deg)
    }
    /// Multiset sums below `deg` from type counts.
    pub fn count_multiset_sum(&self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        self.count_sums::<true>(deg)
    }
    /// Signed Stirling numbers s(n, 0), ..., s(n, n).
    pub fn stirling_first(n: usize) -> Self {
        if n == 0 {
            return Self::one();
        }
        let m = n / 2;
        let f = Self::stirling_first(m);
        let shifted = f.clone().taylor_shift(-T::from(m));
        let mut f = f * shifted;
        if !n.is_multiple_of(2) {
            let c = T::from(n - 1);
            f.data.push(T::zero());
            for i in (1..=n).rev() {
                f[i] = f[i - 1].clone() - f[i].clone() * &c;
            }
            f[0] = T::zero();
        }
        f
    }
    /// Signed Stirling numbers s(k, k), ..., s(n, k).
    pub fn stirling_first_fixed_k(n: usize, k: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        Self::stirling_column::<true>(n, k)
    }
    /// Stirling numbers S(n, 0), ..., S(n, n).
    pub fn stirling_second(n: usize) -> Self {
        if n == 0 {
            return Self::one();
        }
        let mut powers = Self::zeros(n + 1);
        powers[1] = T::one();
        let mut primes = Vec::new();
        for i in 2..=n {
            if powers[i].is_zero() {
                primes.push(i);
                powers[i] = T::from(i).pow(n);
            }
            for &p in &primes {
                if i * p > n {
                    break;
                }
                powers[i * p] = powers[i].clone() * &powers[p];
                if i.is_multiple_of(p) {
                    break;
                }
            }
        }
        let f = T::memorized_factorial(n);
        let inv_fact = T::memorized_inv_fact(&f);
        for (x, c) in powers.iter_mut().zip(inv_fact) {
            *x *= c;
        }
        let signs = Self::from_vec(inv_fact.to_vec()).parity_inversion();
        (powers * signs).prefix(n + 1)
    }
    /// Stirling numbers S(k, k), ..., S(n, k).
    pub fn stirling_second_fixed_k(n: usize, k: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        Self::stirling_column::<false>(n, k)
    }
    /// Bell numbers B(0), ..., B(n).
    pub fn bell_numbers(n: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let f = T::memorized_factorial(n);
        let mut series = Self::from_vec(T::memorized_inv_fact(&f).to_vec());
        series[0] = T::zero();
        let mut result = series.exp(n + 1);
        for (x, c) in result.iter_mut().zip(T::memorized_fact(&f)) {
            *x *= c;
        }
        result
    }
    /// Bernoulli numbers B(0), ..., B(n), with B(1) = -1/2.
    pub fn bernoulli_numbers(n: usize) -> Self {
        let m = n / 2 + 1;
        let f = T::memorized_factorial(2 * m - 1);
        let even = Self::even_bernoulli(T::memorized_inv_fact(&f));
        let mut result = Self::zeros(n + 1);
        let half = T::one() / T::from(2usize);
        let quarter = half.clone() * &half;
        let mut scale = T::one();
        for (i, x) in even.into_iter().enumerate() {
            result[2 * i] = x * &T::memorized_fact(&f)[2 * i] * &scale;
            scale *= &quarter;
        }
        if n > 0 {
            result[1] = -half;
        }
        result
    }
    /// Partition numbers p(0), ..., p(n).
    pub fn partition_numbers(n: usize) -> Self {
        let mut f = Self::zeros(n + 1);
        f[0] = T::one();
        for i in 1.. {
            let j = i * (3 * i - 1) / 2;
            if j > n {
                break;
            }
            f[j] = if i % 2 == 0 { T::one() } else { -T::one() };
            if j + i <= n {
                f[j + i] = f[j].clone();
            }
        }
        f.inv(n + 1)
    }
    /// [x^n] P(x) / Q(x)
    pub fn bostan_mori(mut self, mut rhs: Self, mut n: usize) -> T
    where
        C: NttReuse<T = Vec<T>>,
    {
        let mut res = T::zero();
        rhs.trim_tail_zeros();
        if self.length() >= rhs.length() {
            let r = &self / &rhs;
            if n < r.length() {
                res = r[n].clone();
            }
            self -= r * &rhs;
            self.trim_tail_zeros();
        }
        let degree = rhs.length() - 1;
        let mut k = degree.next_power_of_two();
        let mut folded = degree == k;
        let mut constant = rhs[0].clone();
        let transform = |a, k| {
            if C::use_block_halving(k) {
                C::transform(a, 2 * k)
            } else {
                C::transform_ntt(a, 2 * k)
            }
        };
        let inverse = |f, len, k| {
            if C::use_block_halving(k) {
                C::inverse_transform(f, len)
            } else {
                C::inverse_transform_ntt(f, len)
            }
        };
        let mut p = transform(self.data, k);
        let mut q = transform(rhs.data, k);
        let mut halve = C::rational_halver();
        while n > 0 {
            (p, q) = halve(p, q, !n.is_multiple_of(2));
            constant *= constant.clone();
            n /= 2;
            if n == 0 {
                break;
            }
            let previous = k;
            let shrink = n < k / 2;
            if shrink {
                k /= 2;
            }
            p = if shrink || C::MULTIPLE {
                transform(inverse(p, k, previous), k)
            } else {
                C::double_halved(p)
            };
            q = if shrink || C::MULTIPLE || folded {
                let mut coeffs = inverse(q, k, previous);
                // At degree k the leading term of Q(x)Q(-x) wraps into its known constant.
                if folded {
                    folded = !shrink;
                    if folded {
                        coeffs.push(coeffs[0].clone() - &constant);
                    }
                    coeffs[0] = constant.clone();
                }
                transform(coeffs, k)
            } else {
                C::double_halved(q)
            };
        }
        let p = inverse(p, 1, k);
        res + p[0].clone() / constant
    }
    /// return F(x) where [x^n] P(x) / Q(x) = [x^d-1] P(x) F(x)
    pub fn bostan_mori_msb(self, n: usize) -> Self {
        let d = self.length() - 1;
        if n >= d
            && let Some(window) =
                C::inverse_window(&self.data, n - d + 1, |q, n| Self::from_vec(q).inv(n).data)
        {
            return Self::from_vec(window);
        }
        self.bostan_mori_msb_inner(n, &mut Vec::new(), &mut Vec::new())
            .prefix(d)
    }

    fn bostan_mori_msb_inner(mut self, n: usize, work: &mut Vec<T>, out: &mut Vec<T>) -> Self {
        let d = self.length() - 1;
        if n == 0 {
            return (Self::one() << (d - 1)) / self[0].clone();
        }
        if d >= C::MAX_CYCLIC_LEN || (!C::CYCLIC && d <= 32) {
            let neg = self.clone().parity_inversion();
            let q: Self = (self * &neg).into_iter().step_by(2).collect();
            let w = q.bostan_mori_msb_inner(n / 2, work, out);
            let mut expanded = Self::zeros(2 * d + 1);
            for (x, a) in expanded.iter_mut().skip(1 - n % 2).step_by(2).zip(w) {
                *x = a;
            }
            return expanded.middle_product_inner::<true>(neg);
        }
        // Q(x) Q(-x) = E(x²)² - x² O(x²)². Both squares fit in d + 1 coefficients.
        let even = self.iter().step_by(2).cloned().collect::<Vec<_>>();
        let odd = self.iter().skip(1).step_by(2).cloned().collect::<Vec<_>>();
        self.data.clear();
        self.data.extend_from_slice(&even);
        let mut q = C::square(self.data, d + 1);
        work.clear();
        work.extend_from_slice(&odd);
        *work = C::square(std::mem::take(work), d + 1);
        for (x, y) in q[1..].iter_mut().zip(&*work) {
            *x -= y;
        }
        let w = Self::from_vec(q).bostan_mori_msb_inner(n / 2, work, out);
        let spectrum = C::transform(w.data, d + 1);
        out.resize_with(d + 1, T::zero);
        // Extract [d - 1 + n%2, 2d + n%2) of Q(-x) W(x²) by parity.
        // The wrapped coefficients end before either requested window.
        let start = d - 1 + n % 2;
        for (parity, part) in [even, odd].into_iter().enumerate() {
            work.clear();
            work.extend(part);
            let mut product = C::transform(std::mem::take(work), d + 1);
            C::multiply(&mut product, &spectrum);
            *work = C::inverse_transform(product, d + 1);
            let offset = (start ^ parity) & 1;
            for (x, y) in out[offset..]
                .iter_mut()
                .step_by(2)
                .zip(work[(start + offset) / 2..].iter().cloned())
            {
                *x = if parity == 0 { y } else { -y };
            }
        }
        Self::from_vec(std::mem::replace(out, C::recycle(spectrum)))
    }
    /// x^n mod self
    pub fn pow_mod(self, n: usize) -> Self {
        let d = self.length() - 1;
        let q = self.reversed();
        let u = q.clone().bostan_mori_msb(n);
        let mut f = (u * q).prefix(d).reversed();
        f.trim_tail_zeros();
        f
    }
    pub fn multipoint_evaluation(self, points: &[T]) -> Vec<T>
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available on this CPU.
            return unsafe { self.evaluate_tree_avx2(points) };
        }
        self.evaluate_tree(points)
    }
    /// Values at a r^i for 0 <= i < count. A nonzero r must be invertible.
    pub fn multipoint_evaluation_geometric(self, a: T, r: T, count: usize) -> Vec<T>
    where
        C: NttReuse<T = Vec<T>>,
    {
        let n = self.length();
        if n == 0 || count == 0 {
            return vec![T::zero(); count];
        }
        if r.is_zero() {
            let mut out = vec![self[0].clone(); count];
            out[0] = self.eval(a);
            return out;
        }
        C::multipoint_evaluation_geometric(self.data, a, r, count)
    }
    /// Values at a + i d for 0 <= i < count.
    pub fn multipoint_evaluation_arithmetic(self, a: T, d: T, count: usize) -> Vec<T>
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let points: Vec<_> = std::iter::successors(Some(a), |x| Some(x.clone() + &d))
            .take(count)
            .collect();
        self.multipoint_evaluation(&points)
    }
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn evaluate_tree_avx2(self, points: &[T]) -> Vec<T>
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        self.evaluate_tree(points)
    }
    #[inline(always)]
    fn evaluate_tree(self, points: &[T]) -> Vec<T>
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let n = points.len();
        let eval = |p: &T| self.eval(p.clone());
        if n.min(C::MAX_CYCLIC_LEN) <= 32 || self.length() <= 32 {
            return points.iter().map(eval).collect();
        }
        if n <= C::MAX_CYCLIC_LEN {
            return self.evaluate_chunk(points);
        }
        // The root of each product tree needs a transform covering all its points.
        let (head, tail) = points.split_at(n - C::MAX_CYCLIC_LEN);
        let mut values = Vec::with_capacity(n);
        for chunk in head.chunks(C::MAX_CYCLIC_LEN) {
            if chunk.len() <= 32 {
                values.extend(chunk.iter().map(eval));
            } else {
                values.extend(self.clone().evaluate_chunk(chunk));
            }
        }
        values.extend(self.evaluate_chunk(tail));
        values
    }
    #[inline(always)]
    fn evaluate_chunk(self, points: &[T]) -> Vec<T>
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let n = points.len();
        let width = C::max_interleaved_width();
        if width > 1 && n > 16 * width {
            return self.evaluate_tree_batched(points, width);
        }
        let size = n.next_power_of_two();
        let block = 32;
        let leaves = size / block;
        let mut subproduct_tree = Vec::with_capacity(leaves * 2);
        subproduct_tree.resize_with(leaves * 2, || None);
        let mut leaf_products: Vec<[T; 17]> = Vec::with_capacity(2 * leaves);
        for start in (0..2 * leaves).step_by(8) {
            let points = &points[(start * 16).min(n)..];
            let count = (2 * leaves - start).min(8);
            let products = Self::leaf_products(points);
            leaf_products
                .extend((0..count).map(|lane| std::array::from_fn(|j| products[j][lane].clone())));
        }
        let (pairs, _) = leaf_products.as_chunks::<2>();
        for (i, [left, right]) in pairs.iter().enumerate() {
            let mut product = vec![T::zero(); block + 1];
            for (j, a) in left.iter().enumerate() {
                for (out, b) in product[j..].iter_mut().zip(right) {
                    *out += a.clone() * b;
                }
            }
            subproduct_tree[leaves + i] = Some(C::transform_ntt(product, block * 2));
        }
        for i in (1..leaves).rev() {
            let mut product = subproduct_tree[i * 2].as_ref().unwrap().clone();
            C::multiply_prefix(&mut product, subproduct_tree[i * 2 + 1].as_ref().unwrap());
            if i > 1 {
                product = C::ntt_doubling(product, true);
            }
            subproduct_tree[i] = Some(product);
        }
        let mut product = C::inverse_transform_ntt(subproduct_tree[1].take().unwrap(), size);
        product[0] -= T::one();
        product.push(T::one());
        let mut uptree_t = Vec::with_capacity(leaves * 2);
        uptree_t.resize_with(1, Zero::zero);
        let m = self.length();
        let v = Self::from_vec(product).reversed().prefix(m);
        uptree_t.push(
            self.reversed()
                .quotient_prefix(&v, m)
                .reversed()
                .resized(size),
        );
        for i in 1..leaves {
            let degree = uptree_t[i].length();
            let spectrum = C::transform_ntt(std::mem::take(&mut uptree_t[i].data), degree);
            for node in [i * 2 + 1, i * 2] {
                let mut child = subproduct_tree[node].take().unwrap();
                C::multiply_prefix(&mut child, &spectrum);
                let mut child = C::inverse_transform_ntt(child, degree);
                child.drain(..degree / 2);
                uptree_t.push(Self::from_vec(child));
            }
        }
        let mut result = Vec::with_capacity(n);
        for ((parent, pair), points) in uptree_t[leaves..]
            .iter()
            .zip(pairs)
            .zip(points.chunks(block))
        {
            for (side, points) in points.chunks(16).enumerate() {
                let mut values: [T; 16] = std::array::from_fn(|i| parent[i].clone());
                for (j, p) in pair[1 - side][..16].iter().enumerate() {
                    for (value, w) in values.iter_mut().zip(&parent.data[16 - j..]) {
                        *value += w.clone() * p;
                    }
                }
                let xs = std::array::from_fn(|i| points.get(i).cloned().unwrap_or_else(T::zero));
                let output = Self::leaf_values(&values, &pair[side], &xs);
                result.extend(output.into_iter().take(points.len()));
            }
        }
        result
    }
    #[inline(always)]
    fn evaluate_tree_batched(self, points: &[T], width: usize) -> Vec<T> {
        let (tree, product) = Self::batched_product_tree::<8, false>(points, width);
        self.evaluate_with_tree(points, &tree, product)
    }

    #[inline(always)]
    fn batched_product_tree<const BASE: usize, const RIGHT_ONLY: bool>(
        points: &[T],
        width: usize,
    ) -> (ProductTree<T, BASE>, Vec<T>) {
        let n = points.len();
        let size = n.next_power_of_two();
        let lane_size = size / width;
        let leaf = BASE * width;
        let leading = vec![T::one(); width];
        let mut products = Vec::new();
        let mut product = Vec::with_capacity(leaf + width);
        if !RIGHT_ONLY {
            products.reserve(n.div_ceil(leaf));
        }
        let capacity = |height: u32| {
            if RIGHT_ONLY {
                2 * size
            } else {
                2 * size * height as usize + size + width
            }
        };
        let mut lanes = Vec::with_capacity(capacity((size / leaf).ilog2()));
        let mut roots = vec![T::zero(); leaf];
        for xs in points.chunks(leaf) {
            for (x, p) in roots.iter_mut().zip(xs) {
                *x = -p.clone();
            }
            roots[xs.len()..].fill(T::zero());
            product.clear();
            product.resize(leaf + width, T::one());
            for (i, xs) in roots.chunks_exact(width).enumerate() {
                for k in (1..=i).rev() {
                    let (low, high) = product.split_at_mut(k * width);
                    for ((a, b), x) in high[..width]
                        .iter_mut()
                        .zip(&low[(k - 1) * width..])
                        .zip(xs)
                    {
                        *a = b.clone() + a.clone() * x;
                    }
                }
                for (a, x) in product[..width].iter_mut().zip(xs) {
                    *a *= x;
                }
            }
            let start = lanes.len();
            lanes.extend_from_slice(&product);
            lanes.resize(start + 2 * leaf, T::zero());
            C::transform_interleaved(&mut lanes[start..], width, false);
            if !RIGHT_ONLY {
                products.push(std::mem::take(&mut product));
            }
        }
        let (lower, product) =
            Self::build_product_tree::<RIGHT_ONLY>(&mut lanes, 2 * leaf, size, &leading);
        // Each column is a separate product tree until their roots meet.
        let mut top = Vec::with_capacity(capacity(width.ilog2()));
        for j in 0..width {
            let i = top.len();
            top.extend(product.iter().skip(j).step_by(width).cloned());
            top.resize(i + 2 * lane_size, T::zero());
            C::transform_interleaved(&mut top[i..], 1, false);
        }
        let (upper, product) =
            Self::build_product_tree::<RIGHT_ONLY>(&mut top, 2 * lane_size, size, &leading[..1]);
        (
            ProductTree {
                width,
                products,
                top,
                upper,
                lanes,
                lower,
            },
            product,
        )
    }

    // The second vector is a work buffer of the same length.
    fn tree_root(self, product: Vec<T>) -> (Vec<T>, Vec<T>) {
        let size = product.len() - 1;
        let m = self.length();
        let divisor = Self::from_vec(product).reversed().prefix(m);
        let root = self
            .reversed()
            .quotient_prefix(&divisor, m)
            .reversed()
            .resized(size)
            .data;
        (root, divisor.resized(size).data)
    }

    #[inline(always)]
    fn evaluate_with_tree<const BASE: usize>(
        self,
        points: &[T],
        tree: &ProductTree<T, BASE>,
        product: Vec<T>,
    ) -> Vec<T> {
        let ProductTree {
            width,
            products,
            top,
            upper,
            lanes,
            lower,
        } = tree;
        let width = *width;
        let n = points.len();
        let size = n.next_power_of_two();
        let lane_size = size / width;
        let leaf = BASE * width;
        let (mut root, mut windows) = self.tree_root(product);
        // Every level except the last in each tree extracts twice the high half.
        let scale = (T::one() / (T::one() + T::one())).pow(upper.len() + lower.len() - 2);
        for x in &mut root {
            *x *= &scale;
        }
        C::transform_interleaved(&mut root, 1, false);
        Self::descend_product_tree(top, upper, 0, &mut root, &mut windows, 1);
        for (j, column) in root.chunks_exact(lane_size).enumerate() {
            for (x, y) in windows.iter_mut().skip(j).step_by(width).zip(column) {
                *x = y.clone();
            }
        }
        C::transform_interleaved(&mut windows, width, false);
        Self::descend_product_tree(lanes, lower, 0, &mut windows, &mut root, width);
        let mut result = root;
        result.clear();
        for ((polynomial, product), xs) in windows
            .chunks_exact_mut(leaf)
            .zip(products)
            .zip(points.chunks(leaf))
        {
            // The product is monic, so the diagonal contribution is already in place.
            for i in 1..BASE {
                let (low, row) = polynomial.split_at_mut(i * width);
                for (output, coeff) in low
                    .chunks_exact_mut(width)
                    .zip(product[(BASE - i) * width..].chunks_exact(width))
                {
                    for ((a, b), c) in output.iter_mut().zip(coeff).zip(&*row) {
                        *a += b.clone() * c;
                    }
                }
            }
            let start = result.len();
            for _ in 0..BASE {
                result.extend_from_slice(&polynomial[leaf - width..]);
            }
            for row in polynomial[..leaf - width].rchunks_exact(width) {
                for (eval, xs) in result[start..]
                    .chunks_exact_mut(width)
                    .zip(xs.chunks(width))
                {
                    for ((y, x), c) in eval.iter_mut().zip(xs).zip(row) {
                        *y = y.clone() * x + c;
                    }
                }
            }
        }
        result.truncate(n);
        result
    }

    fn build_product_tree<const RIGHT_ONLY: bool>(
        tree: &mut Vec<T>,
        mut degree: usize,
        size: usize,
        lead: &[T],
    ) -> (Vec<Range<usize>>, Vec<T>) {
        let width = lead.len();
        let mut layers = Vec::new();
        let mut rights = Vec::new();
        if RIGHT_ONLY {
            rights.reserve(size * (2 * size / degree).ilog2() as usize);
        }
        let mut start = 0;
        loop {
            if !(tree.len() - start).is_multiple_of(2 * degree) {
                // Missing points contribute a power of x to the monic product.
                let i = tree.len();
                tree.resize(i + degree, T::zero());
                tree[i + degree / 2..i + degree / 2 + width].fill(T::one());
                C::transform_interleaved(&mut tree[i..], width, false);
            }
            let end = tree.len();
            if RIGHT_ONLY {
                // Newton descent needs only the right product. Overwrite each
                // pair with the parent's two half-transforms in the same space.
                let offset = rights.len();
                for pair in tree.chunks_exact_mut(2 * degree) {
                    let (a, b) = pair.split_at_mut(degree);
                    rights.extend_from_slice(b);
                    C::multiply_interleaved(a, b, width);
                    if degree < size {
                        b.clone_from_slice(a);
                        Self::negacyclic_half(b, width, lead);
                    }
                }
                layers.push(offset..rights.len());
            } else {
                layers.push(start..end);
                for i in (start..end).step_by(2 * degree) {
                    let next = tree.len();
                    tree.extend_from_within(i..i + degree);
                    let (children, parent) = tree.split_at_mut(next);
                    C::multiply_interleaved(parent, &children[i + degree..i + 2 * degree], width);
                    if degree < size {
                        Self::double_interleaved(tree, next, width, lead);
                    }
                }
                start = end;
            }
            if degree == size {
                let mut root = if RIGHT_ONLY {
                    tree.truncate(size);
                    std::mem::replace(tree, rights)
                } else {
                    let mut root = Vec::with_capacity(size + width);
                    root.extend_from_slice(&tree[end..]);
                    tree.truncate(end);
                    root
                };
                C::transform_interleaved(&mut root, width, true);
                for x in &mut root[..width] {
                    *x -= T::one();
                }
                root.extend_from_slice(lead);
                return (layers, root);
            }
            degree *= 2;
        }
    }

    fn descend_product_tree(
        tree: &[T],
        layers: &[Range<usize>],
        index: usize,
        values: &mut [T],
        scratch: &mut [T],
        width: usize,
    ) {
        let Some((layer, lower)) = layers.split_last() else {
            return;
        };
        let degree = values.len();
        let half = degree / 2;
        let Some(pair) = tree[layer.clone()].get(index * 2 * degree..(index + 1) * 2 * degree)
        else {
            return;
        };
        // Each child receives the high half of the product with its sibling.
        let left = &mut scratch[..degree];
        left.clone_from_slice(values);
        C::multiply_interleaved(values, &pair[..degree], width);
        C::multiply_interleaved(left, &pair[degree..], width);
        for child in [&mut *values, &mut *left] {
            if lower.is_empty() {
                C::transform_interleaved(child, width, true);
            } else {
                // Cyclic and negacyclic evaluation give low + high and low − high.
                let (low, high) = child.split_at_mut(half);
                C::transform_interleaved_negacyclic(high, width, true);
                C::transform_interleaved(high, width, false);
                for (x, y) in high.iter_mut().zip(low) {
                    *x = y.clone() - &*x;
                }
            }
        }
        values[..half].clone_from_slice(&left[half..]);
        for (i, child) in values.chunks_exact_mut(half).enumerate() {
            Self::descend_product_tree(tree, lower, 2 * index + i, child, scratch, width);
        }
    }

    fn double_interleaved(f: &mut Vec<T>, start: usize, width: usize, leading: &[T]) {
        let n = f.len();
        f.extend_from_within(start..);
        Self::negacyclic_half(&mut f[n..], width, leading);
    }

    fn negacyclic_half(upper: &mut [T], width: usize, leading: &[T]) {
        C::transform_interleaved(upper, width, true);
        // The coefficient of x^n contributes with opposite signs in the two halves.
        for (a, c) in upper.iter_mut().zip(leading) {
            *a -= c.clone() + c;
        }
        C::transform_interleaved_negacyclic(upper, width, false);
    }

    #[inline(always)]
    fn leaf_products(xs: &[T]) -> [[T; 8]; 17] {
        let mut product = std::array::from_fn(|_| std::array::from_fn(|_| T::one()));
        for j in 0..16 {
            let x: [T; 8] =
                std::array::from_fn(|lane| xs.get(16 * lane + j).cloned().unwrap_or_else(T::zero));
            for k in (1..=j).rev() {
                for (lane, x) in x.iter().enumerate() {
                    product[k][lane] = product[k - 1][lane].clone() - x.clone() * &product[k][lane];
                }
            }
            for (p, x) in product[0].iter_mut().zip(x) {
                *p *= -x;
            }
        }
        product
    }
    #[inline(always)]
    fn leaf_values(values: &[T], product: &[T], xs: &[T; 16]) -> [T; 16] {
        let mut remainder: [T; 16] = std::array::from_fn(|_| T::zero());
        for (j, value) in values.iter().enumerate() {
            for (r, p) in remainder[..=j].iter_mut().zip(&product[16 - j..]) {
                *r += value.clone() * p;
            }
        }
        let mut output = std::array::from_fn(|_| remainder[15].clone());
        for coeff in remainder[..15].iter().rev() {
            for (out, x) in output.iter_mut().zip(xs) {
                *out *= x;
                *out += coeff;
            }
        }
        output
    }
    pub fn product_all<I, F>(iter: I, deg: usize) -> Self
    where
        I: IntoIterator<Item = F>,
        F: IntoIterator<Item = T>,
        F::IntoIter: ExactSizeIterator,
    {
        let mut zero = false;
        let mut degree = 0;
        let iter = iter.into_iter().map(IntoIterator::into_iter).filter(|f| {
            if f.len() == 0 {
                zero = true;
            } else {
                degree += f.len() - 1;
            }
            !zero
        });
        let width = C::max_interleaved_width();
        let result = if width <= 1 || deg < 64 {
            merge_by_length(iter.map(Self::from_iter), Self::length, |a, b| {
                let product = if a.length() == 1 { b * &a[0] } else { a * b };
                product.prefix(deg)
            })
            .unwrap_or_else(Self::one)
        } else {
            Self::product_lanes(iter, width, deg)
        };
        if zero {
            // An empty factor contributes length zero, so convolution yields
            // one fewer coefficient than the product of the nonempty factors.
            Self::zeros(degree.min(deg))
        } else {
            result
        }
    }

    fn product_lanes(
        iter: impl Iterator<Item = impl ExactSizeIterator<Item = T>>,
        width: usize,
        deg: usize,
    ) -> Self {
        let mut remaining = Vec::new();
        let mut slots = vec![(Vec::new(), 0); 65];
        let mut constant = None;
        for mut f in iter {
            match f.len() {
                1 => *constant.get_or_insert_with(T::one) *= f.next().unwrap(),
                n if n <= slots.len() => {
                    let (rows, used) = &mut slots[n - 1];
                    if *used == 0 {
                        rows.resize_with(rows.len() + n * width, T::zero);
                    }
                    let start = rows.len() - n * width + *used;
                    for (i, x) in f.enumerate() {
                        rows[start + i * width] = x;
                    }
                    *used += 1;
                    if *used == width {
                        *used = 0;
                    }
                }
                _ => remaining.push(f.collect::<Vec<_>>()),
            }
        }
        // Complete batches are already ordered by decreasing degree. Partial
        // batches join the upper tree as individual polynomials.
        let rows = slots
            .iter()
            .enumerate()
            .rev()
            .flat_map(|(i, (rows, used))| {
                let size = (i + 1) * width;
                let mut len = rows.len();
                if *used != 0 {
                    len -= size;
                    for j in 0..*used {
                        remaining.push(rows[len + j..].iter().step_by(width).cloned().collect());
                    }
                }
                rows[..len].chunks_exact(size)
            });
        let lanes = Self::product_interleaved(rows, width, deg);
        if !lanes.is_empty() {
            let start = remaining.len();
            remaining.resize_with(start + width, || vec![T::zero(); lanes.len() / width]);
            for (i, row) in lanes.chunks_exact(width).enumerate() {
                for (f, x) in remaining[start..].iter_mut().zip(row) {
                    f[i] = x.clone();
                }
            }
        }
        let mut result = match remaining.len() {
            0 => Self::one(),
            1 => Self::from_vec(remaining.pop().unwrap()),
            _ => Self::from_vec(Self::product_interleaved(
                remaining.iter().map(Vec::as_slice),
                1,
                deg,
            )),
        };
        if let Some(c) = constant {
            result.truncate(deg);
            result *= c;
        }
        result
    }

    fn product_interleaved<'a>(
        rows: impl Iterator<Item = &'a [T]>,
        width: usize,
        deg: usize,
    ) -> Vec<T>
    where
        T: 'a,
    {
        let mut rows: Vec<_> = rows.collect();
        if rows.len() <= 1 {
            return rows.pop().unwrap_or_default().to_vec();
        }
        if width == 1 {
            rows.sort_unstable_by_key(|a| std::cmp::Reverse(a.len()));
        }
        let mut sums = Vec::with_capacity(rows.len() + 1);
        sums.push(0);
        for row in &rows {
            sums.push(sums.last().unwrap() + row.len() / width - 1);
        }
        let degree = sums[rows.len()];
        if degree > C::MAX_CYCLIC_LEN || degree / 2 >= deg {
            // Split convolutions beyond the root order and truncate long products early.
            let merge = |a, b| {
                let mut c = C::convolve(a, b);
                c.truncate(deg);
                c
            };
            if width == 1 {
                let rows = rows.into_iter().map(<[T]>::to_vec);
                return merge_by_length(rows, Vec::len, merge).unwrap();
            }
            let mut result = vec![T::zero(); (degree + 1).min(deg) * width];
            for i in 0..width {
                let lane = rows
                    .iter()
                    .map(|a| a[i..].iter().step_by(width).cloned().collect());
                let product = merge_by_length(lane, Vec::len, merge).unwrap();
                for (x, y) in result[i..].iter_mut().step_by(width).zip(product) {
                    *x = y;
                }
            }
            return result;
        }
        let mut result = Vec::with_capacity((degree.next_power_of_two() + 1) * width);
        Self::product_branch(&rows, &sums, width, 0, &mut result, &mut Vec::new());
        result.truncate(deg.saturating_mul(width));
        result
    }

    // A transformed product includes its leading row after the parent's transform.
    // This recovers the term that wraps when the degree is a power of two.
    fn product_branch(
        rows: &[&[T]],
        sums: &[usize],
        width: usize,
        target: usize,
        out: &mut Vec<T>,
        scratch: &mut Vec<Vec<T>>,
    ) {
        let degree = sums[rows.len()] - sums[0];
        out.clear();
        // At width one, doubling must not cross the layout change at length 64.
        if rows.len() == 1 || degree <= 4 || width == 1 && degree <= 32 {
            out.extend_from_slice(rows[0]);
            for &right in &rows[1..] {
                let len = out.len();
                out.resize(len + right.len() - width, T::zero());
                for start in (0..len).step_by(width).rev() {
                    let (row, tail) = out[start..].split_at_mut(width);
                    for (z, y) in tail
                        .chunks_exact_mut(width)
                        .zip(right[width..].chunks_exact(width))
                    {
                        for ((z, x), y) in z.iter_mut().zip(&*row).zip(y) {
                            *z += x.clone() * y;
                        }
                    }
                    for (x, y) in row.iter_mut().zip(right) {
                        *x *= y;
                    }
                }
            }
        } else {
            let half = sums[0] + degree / 2;
            let mut i = 1 + sums[1..rows.len() - 1].partition_point(|&x| x < half);
            if i > 1 && sums[i].abs_diff(half) > half - sums[i - 1] {
                i -= 1;
            }
            let size = degree.next_power_of_two() * width;
            let mut right = scratch.pop().unwrap_or_default();
            right.clear();
            right.reserve(size + width);
            Self::product_branch(&rows[..i], &sums[..=i], width, size, out, scratch);
            Self::product_branch(&rows[i..], &sums[i..], width, size, &mut right, scratch);
            let (lo, lead) = out.split_at_mut(size);
            C::multiply_interleaved(lo, &right[..size], width);
            for (x, y) in lead.iter_mut().zip(&right[size..]) {
                *x *= y;
            }
            if target == size {
                scratch.push(right);
                return;
            }
            if target == 2 * size {
                right[..width].clone_from_slice(lead);
                out.truncate(size);
                let correction = if degree * width == size {
                    &right[..width]
                } else {
                    &[]
                };
                Self::double_interleaved(out, 0, width, correction);
                out.extend_from_slice(&right[..width]);
                scratch.push(right);
                return;
            }
            C::transform_interleaved(lo, width, true);
            if degree * width == size {
                for (x, y) in lo.iter_mut().zip(lead) {
                    *x -= &*y;
                }
            }
            out.truncate((degree + 1) * width);
            scratch.push(right);
        }
        if target != 0 {
            let last = out.len() - width;
            out.resize(target, T::zero());
            out.extend_from_within(last..last + width);
            C::transform_interleaved(&mut out[..target], width, false);
        }
    }
    pub fn sum_all_rational<I>(iter: I, deg: usize) -> (Self, Self)
    where
        I: IntoIterator<Item = (Self, Self)>,
    {
        merge_by_length(
            iter,
            |(a, b)| a.length().max(b.length()),
            |(a, b), (c, d)| {
                if a.length().max(b.length()) + c.length().max(d.length()) <= 10 {
                    let n = (a.length() + d.length()).max(c.length() + b.length());
                    let mut numerator = Self::zeros(n.saturating_sub(1).min(deg));
                    let mut denominator =
                        Self::zeros((b.length() + d.length()).saturating_sub(1).min(deg));
                    let add_product = |f: &Self, g: &Self, sum: &mut Self| {
                        for (i, x) in f.iter().take(sum.length()).enumerate() {
                            for (z, y) in sum.data[i..].iter_mut().zip(g) {
                                *z += x.clone() * y;
                            }
                        }
                    };
                    add_product(&a, &d, &mut numerator);
                    add_product(&c, &b, &mut numerator);
                    add_product(&b, &d, &mut denominator);
                    return (numerator, denominator);
                }
                let denominator = (&b * &d).prefix(deg);
                let numerator = (a * d).prefix(deg) + (c * b).prefix(deg);
                (numerator, denominator)
            },
        )
        .unwrap_or_else(|| (Self::zero(), Self::one()))
    }
    /// The k-th term of the sequence with characteristic series `self` = 1 - c_1 x - c_2 x^2 - ...
    /// and initial terms `a`, at least as many as the recurrence needs.
    pub fn kth_term_of_linear_recurrence(self, a: Vec<T>, k: usize) -> T
    where
        C: NttReuse<T = Vec<T>>,
    {
        if let Some(x) = a.get(k) {
            return x.clone();
        }
        let n = a.len();
        let p = (Self::from_vec(a) * &self).prefix(n).trimmed();
        p.bostan_mori(self, k)
    }
    pub fn kth_term(a: Vec<T>, k: usize) -> T
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if let Some(x) = a.get(k) {
            return x.clone();
        }
        Self::berlekamp_massey(&a).kth_term_of_linear_recurrence(a, k)
    }
    /// sum_i a_i exp(b_i x)
    pub fn linear_sum_of_exp<I>(iter: I, deg: usize) -> Self
    where
        I: IntoIterator<Item = (T, T)>,
    {
        if deg == 0 {
            return Self::zero();
        }
        let (weights, points): (Vec<_>, Vec<_>) =
            iter.into_iter().filter(|(a, _)| !a.is_zero()).unzip();
        let mut f = Self::linear_fractions(points, weights, deg);
        let table = T::memorized_factorial(deg - 1);
        for (x, c) in f.iter_mut().zip(T::memorized_inv_fact(&table)) {
            *x *= c;
        }
        f
    }
    /// sum_i (a_i x)^j
    pub fn sum_of_powers<I>(iter: I, deg: usize) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let mut n = T::zero();
        let prod = Self::product_all(
            iter.into_iter().map(|a| {
                n += T::one();
                [T::one(), -a]
            }),
            deg,
        );
        (-prod.log(deg).diff() << 1) + Self::from_vec(vec![n])
    }

    pub fn power_projection(&self, w: &[T], m: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if w.is_empty() {
            return Self::zeros(m);
        }
        if m <= 1 {
            return Self::from_vec(vec![w[0].clone(); m]);
        }
        let plan = Substitution::<C>::new(&self.data, w.len());
        let weights = w.iter().rev().cloned().collect::<Vec<_>>();
        let mut values = plan.project(&weights, w.len());
        let c = self.coeff(0);
        if c.is_zero() {
            return Self::from_vec(values).resized(m);
        }
        // The binomial transform is sum_j values[j] z^j / (1-cz)^(j+1).
        // Combine adjacent numerators over a common denominator without factorials.
        let n = m.min(w.len()).next_power_of_two();
        values.resize(n, T::zero());
        let mut denominator = vec![T::one(), -c];
        let mut width = 1;
        while width < n {
            for row in values.chunks_exact_mut(2 * width) {
                let prod = C::convolve(row[..width].to_vec(), denominator.clone());
                row[..width].clone_from_slice(&prod[..width]);
                for (x, y) in row[width..].iter_mut().zip(&prod[width..]) {
                    *x += y;
                }
            }
            width *= 2;
            denominator = C::square(denominator, width + 1);
        }
        Self::from_vec(values)
            .quotient_prefix(&Self::from_vec(denominator), m)
            .resized(m)
    }

    pub fn compositional_inverse(&self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if deg == 0 {
            return Self::zero();
        }
        if deg == 1 {
            return Self::from_vec(vec![T::zero()]);
        }
        debug_assert!(self[0].is_zero());
        debug_assert!(!self[1].is_zero());

        let inv_c = T::one() / &self[1];
        let f = &self.data[1..deg.min(self.length())];
        if f[1..].iter().all(Zero::is_zero) {
            let mut g = Self::zeros(deg);
            g[1] = inv_c;
            return g;
        }
        let mut p = f.iter().cloned().map(Neg::neg).collect::<Vec<_>>();
        p[0] += T::one();
        // Q_1(x,y) = y - f(x). After eliminating the signs of x, Q_r(g(y)^r,y) = 0.
        // Its packed coefficients give 1 - p(y) = (y/g(y))^r mod y^r.
        let mut p = C::reversion_norms(p, deg - 1, None, None).unwrap();
        p[0] -= T::one();
        let exponent = -T::one() / T::from((deg - 1).next_power_of_two());
        Self::from_vec(p).pow_with_constant(0, exponent.into(), deg - 1, inv_c) << 1
    }
    /// Polynomial substitution self(inner) modulo x^deg.
    /// For nonzero inner(0), factorials through the degree of self must be invertible.
    pub fn compose(&self, inner: &Self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if deg == 0 {
            return Self::zero();
        }
        let plan = Substitution::<C>::new(&inner.data, deg - 1);
        let shifted;
        let outer = if inner.data.first().is_none_or(Zero::is_zero) || self.length() == 0 {
            self
        } else {
            shifted = self.clone().taylor_shift(inner[0].clone());
            &shifted
        };
        plan.compose(outer, inner, deg)
    }
    /// self(eta d/dx)(b) modulo x^deg. Requires eta divisible by x² and deg below the characteristic.
    pub fn apply_derivation(&self, eta: &Self, b: &Self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let Some(d) = eta.iter().take(deg).position(|v| !v.is_zero()) else {
            return b.prefix_ref(deg).resized(deg) * self.coeff(0);
        };
        assert!(d >= 2);
        let g = d - 1;
        let c = eta[d].clone();
        let len = deg - d;
        let mut u = Self::from_vec(eta.data[d..deg.min(eta.length())].to_vec()).inv(len);
        let nu = c.clone() * u.coeff(g);

        let factorial = T::memorized_factorial(g.max(len));
        let inv = |i| T::memorized_inv(&factorial, i);
        let scale = c.clone() * T::from(g);
        for (i, x) in u.iter_mut().enumerate() {
            *x *= scale.clone()
                * match i.cmp(&g) {
                    std::cmp::Ordering::Less => inv(g - i),
                    std::cmp::Ordering::Equal => T::zero(),
                    std::cmp::Ordering::Greater => -inv(i - g),
                };
        }
        // H=x W^(-1/g) conjugates eta d/dx to c x^(g+1)/(1+nu x^g) d/dx.
        // Newton iteration for W + nu x^g log W = U.
        let mut w = u.prefix_ref(g);
        while w.length() < len {
            let m = w.length();
            let end = len.min(2 * m);
            let log = w.log(end - g);
            let diff: Self = (m..end)
                .map(|i| u[i].clone() - nu.clone() * &log[i - g])
                .collect();
            let mut den = w.prefix_ref(end - m);
            if g < end - m {
                den[g] += &nu;
            }
            let high = diff.quotient_prefix(&den, end - m) * w.prefix_ref(end - m);
            w.data.extend_from_slice(&high.data[..end - m]);
        }
        let h = w.pow((-inv(g)).into(), len) << 1;
        let plan = Substitution::<C>::new(&h.data, deg - 1);
        let input = b.undo_substitution(&h, deg, &plan);
        let derivation = NormalDerivation { g, c, nu };
        let result = derivation.apply(&input, &self.data);
        plan.compose(&result, &h, deg)
    }
    /// Returns self iterated k times modulo x^deg and [x^(deg-1)] of iterates k..k+deg.
    /// Requires zero constant, nonzero linear coefficient and deg below the characteristic.
    pub fn compositional_power(&self, k: usize, deg: usize) -> (Self, Vec<T>)
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if deg <= 1 {
            return (Self::zeros(deg), vec![T::zero(); deg]);
        }
        assert!(self[0].is_zero() && !self[1].is_zero());
        let a = &self[1];
        let mut powers = vec![T::one(); deg];
        let mut inverse_divisors = vec![T::zero(); deg];
        let mut period = deg;
        let mut product = T::one();
        for i in 1..deg {
            powers[i] = powers[i - 1].clone() * a;
            if powers[i] == T::one() {
                period = period.min(i);
            } else {
                inverse_divisors[i] = product.clone();
                product *= powers[i].clone() - T::one();
            }
        }
        product = T::one() / product;
        for i in (1..deg).rev() {
            if powers[i] != T::one() {
                inverse_divisors[i] *= &product;
                product *= powers[i].clone() - T::one();
            }
        }
        let mut solver = CompositionalPowerSolver {
            f: self,
            period,
            powers,
            inverse_divisors,
            factorial: T::memorized_factorial(deg - 1),
            kernels: Vec::new(),
        };
        solver.solve(k, deg)
    }
    /// f(x) <- f(x + a)
    pub fn taylor_shift(self, a: T) -> Self {
        // SAFETY: simd_backend checks the features enabled by each version.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { self.taylor_shift_avx512(a) },
            unsafe { self.taylor_shift_avx2(a) },
            self.taylor_shift_inner(a)
        )
    }

    crate::avx_helper!(@versions taylor_shift_avx512, taylor_shift_avx2;
        (self, a: T) -> Self {
            self.taylor_shift_inner(a)
        }
    );

    #[inline(always)]
    fn taylor_shift_inner(mut self, a: T) -> Self {
        let n = self.length();
        let direct = if C::CYCLIC { 104 } else { 56 };
        if n <= direct {
            for i in (1..n).rev() {
                for j in i..n {
                    let t = self[j].clone() * &a;
                    self[j - 1] += t;
                }
            }
            return self;
        }
        let inverse = fill_factorials::<64, _>(&mut self.data, |x, y| *x *= y);
        self.data.reverse();
        let mut b = T::one();
        const WIDTH: usize = 32;
        let mut powers: [_; WIDTH] = std::array::from_fn(|_| {
            let x = b.clone();
            b *= &a;
            x
        });
        let mut g = Vec::with_capacity((n * 2 - 2).next_power_of_two());
        let (rows, tail) = inverse.as_chunks::<WIDTH>();
        for row in rows {
            let mut values = row.clone();
            for j in 0..WIDTH {
                values[j] *= &powers[j];
                powers[j] *= &b;
            }
            g.extend(values);
        }
        g.extend(tail.iter().zip(powers).map(|(x, y)| x.clone() * y));
        self *= Self::from_vec(g);
        self.truncate(n);
        self.data.reverse();
        for (coef, c) in self.iter_mut().zip(&inverse) {
            *coef *= c;
        }
        self
    }

    /// (sin(f), cos(f)) modulo x^deg over a prime field. Requires f(0) = 0
    /// and deg at most the characteristic.
    pub fn sin_cos(&self, deg: usize) -> (Self, Self)
    where
        T: FormalPowerSeriesCoefficientSqrt,
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        debug_assert!(self.coeff(0).is_zero());
        if deg <= 2 {
            return (self.prefix_ref(deg).resized(deg), Self::one().resized(deg));
        }
        if deg <= C::MAX_CYCLIC_LEN
            && let Some(i) = (-T::one()).sqrt_coefficient()
        {
            let f = self.prefix_ref(deg) * &i;
            let mut e = f.exp(deg);
            let mut inverse = e.inv(deg);
            let half = T::one() / T::from(2);
            let factor = -i * &half;
            for (x, y) in e.iter_mut().zip(inverse.iter_mut()) {
                let cos = (x.clone() + &*y) * &half;
                *x = (x.clone() - &*y) * &factor;
                *y = cos;
            }
            return (e, inverse);
        }
        let mut df = self.prefix_ref(deg);
        Self::multiply_degrees(&mut df.data, 0, T::one());
        let table = T::memorized_factorial(deg - 1);
        let mut sin = Self::zeros(deg);
        let mut cos = Self::zeros(deg);
        cos[0] = T::one();
        let mut m = deg;
        while m > 128 {
            m = m.div_ceil(2);
        }
        for k in 1..m {
            let mut s = T::zero();
            let mut c = T::zero();
            for (j, x) in df.iter().enumerate().take(k + 1).skip(1) {
                s += cos[k - j].clone() * x;
                c -= sin[k - j].clone() * x;
            }
            let inv = T::memorized_inv(&table, k);
            sin[k] = s * &inv;
            cos[k] = c * inv;
        }
        while m < deg {
            let n = (2 * m).min(deg);
            let s = sin.prefix_ref(m);
            let c = cos.prefix_ref(m);
            // For z = c + i s, recover the high half of i f - log z from
            // |z|^2 and (arg z)' = (s' c - c' s) / |z|^2.
            let norm = (&s * &s + &c * &c) >> m;
            let cross = (s.clone().diff() * &c - c.clone().diff() * &s) >> (m - 1);
            let extra = df.prefix_ref(n - m) * &norm;
            let angle: Self = (m..n)
                .map(|k| {
                    let j = k - m;
                    (df.coeff(k) + extra.coeff(j) - cross.coeff(j)) * T::memorized_inv(&table, k)
                })
                .collect();
            let real = norm * -T::memorized_inv(&table, 2);
            let ds = (&s * &real + &c * &angle).resized(n - m);
            let dc = (c * real - s * angle).resized(n - m);
            sin.data[m..n].clone_from_slice(&ds.data);
            cos.data[m..n].clone_from_slice(&dc.data);
            m = n;
        }
        (sin, cos)
    }

    /// (cx+d)^n f((ax+b)/(cx+d)), where n = len(f)-1 counts trailing zeros.
    /// Requires n! invertible and c zero or invertible. Allows d = 0 and singular matrices.
    pub fn compose_mobius(mut self, a: T, b: T, c: T, d: T) -> Self {
        if self.length() <= 1 {
            return self;
        }
        if c.is_zero() {
            let mut power = T::one();
            for x in self.iter_mut().rev() {
                *x *= &power;
                power *= &d;
            }
            self = self.taylor_shift(b);
            self.scale_variable(&a);
        } else {
            let inv = T::one() / &c;
            let center = a * &inv;
            let slope = (b - center.clone() * &d) * &inv;
            let scale = c.pow(self.length() - 1);
            self = self.taylor_shift(center) * scale;
            self.scale_variable(&slope);
            self = self.reversed().taylor_shift(d * inv);
        }
        self
    }

    /// x^n f(x + 1/x) for n = len(f)-1. Requires (2n)! invertible.
    pub fn compose_x_plus_reciprocal(self) -> Self {
        if self.length() <= 1 {
            return self;
        }
        let n = self.length() - 1;
        let direct = if C::CYCLIC { 1024 } else { 2048 };
        if self.length() <= direct {
            // Horner's rule on the upper half of the palindromic result.
            let mut g = Self::zeros(2 * n + 1);
            for (i, x) in self.into_iter().rev().enumerate() {
                let middle = 2 * n - i;
                if i >= 2 {
                    g[middle] = g[middle + 2].clone() + &g[middle + 2];
                }
                for j in middle + 1..2 * n - 1 {
                    let t = g[j + 2].clone();
                    g[j] += t;
                }
                g[middle] += x;
            }
            for j in 0..n {
                g[j] = g[2 * n - j].clone();
            }
            return g;
        }
        // x + 1/x = 2 + (x-1)^2/x, and x/(x-1)^2 = (1/(x-1)+1/2)^2 - 1/4.
        let half = T::one() / T::from(2);
        let f = self
            .taylor_shift(T::from(2))
            .reversed()
            .taylor_shift(-half.clone() * &half);
        let mut g = Self::zeros(2 * n + 1);
        for (y, x) in g.iter_mut().step_by(2).zip(f) {
            *y = x;
        }
        // The result is palindromic. Only the high half of the shift by -1
        // is needed, so the last convolution takes two inputs of length n+1.
        let mut h = g.taylor_shift(half).prefix(n + 1);
        let table = T::memorized_factorial(2 * n);
        let inv = T::memorized_inv_fact(&table);
        for (x, w) in h.iter_mut().zip(T::memorized_fact(&table).iter().rev()) {
            *x *= w;
        }
        let kernel = Self::from_vec(inv[..=n].to_vec()).parity_inversion();
        let mut result = (h * kernel).prefix(n + 1);
        for (x, w) in result.iter_mut().zip(inv.iter().rev()) {
            *x *= w;
        }
        for i in (0..n).rev() {
            result.data.push(result[i].clone());
        }
        result
    }

    /// f(exp(cx)) modulo x^deg. Requires (deg-1)! invertible.
    pub fn compose_exp(&self, c: T, deg: usize) -> Self {
        if deg == 0 || self.length() == 0 {
            return Self::zeros(deg);
        }
        // The exponent zero contributes only to the constant. Omitting it can
        // halve the product tree when the length is a power of two plus one.
        let mut out = Self::linear_sum_of_exp(
            self.iter()
                .enumerate()
                .skip(1)
                .map(|(i, x)| (x.clone(), T::from(i) * &c)),
            deg,
        );
        out[0] += &self[0];
        out
    }

    /// Recover the n coefficients of g from f(x) = g(exp(cx)) mod x^n, n = len(f).
    /// Requires c and (n-1)! invertible.
    pub fn inverse_compose_exp(mut self, c: T) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let n = self.length();
        if n <= 1 {
            return self;
        }
        assert!(!c.is_zero());
        let table = T::memorized_factorial(n - 1);
        let inv_c = T::one() / c;
        let direct = if C::CYCLIC { 80 } else { 768 };
        if C::CYCLIC && n > direct && n <= 32768 && n <= C::MAX_CYCLIC_LEN / 2 {
            // g(1+x) = f(log(1+x)/c).
            let mut inner = Self::zeros(n);
            for (i, x) in inner.iter_mut().enumerate().skip(1) {
                let y = T::memorized_inv(&table, i) * &inv_c;
                *x = if i % 2 == 1 { y } else { -y };
            }
            return self.compose(&inner, n).taylor_shift(-T::one());
        }
        self.scale_variable(&inv_c);
        for (x, y) in self.iter_mut().zip(T::memorized_fact(&table)) {
            *x *= y;
        }
        if n <= direct || n > C::MAX_CYCLIC_LEN {
            // Replace monomials by falling factorials in the moment functional.
            for i in 1..n {
                let b = T::from(i);
                for j in (i + 1..n).rev() {
                    let t = self[j - 1].clone() * &b;
                    self[j] -= t;
                }
            }
            for (x, w) in self.iter_mut().zip(T::memorized_inv_fact(&table)) {
                *x *= w;
            }
            return self.taylor_shift(-T::one());
        }
        // Multiply the moment series by product (1-kx), then evaluate the
        // reversed numerator at k and divide by the other linear factors.
        let q = Self::stirling_first(n).reversed().prefix(n);
        let p = (self * q).resized(n).reversed();
        let mut values = p.multipoint_evaluation_arithmetic(T::zero(), T::one(), n);
        let inv = T::memorized_inv_fact(&table);
        for (i, x) in values.iter_mut().enumerate() {
            *x *= inv[i].clone() * &inv[n - 1 - i];
            if (n - 1 - i) % 2 == 1 {
                *x = -x.clone();
            }
        }
        Self::from_vec(values)
    }

    /// Product of f(r^j x) for 0 <= j < count modulo x^deg over a prime
    /// field of characteristic at least deg.
    pub fn product_geometric(&self, r: T, count: usize, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if count <= 1 || r.is_one() {
            return self.pow(count, deg);
        }
        let Some(k) = self
            .iter()
            .take(deg.div_ceil(count))
            .position(|x| !x.is_zero())
        else {
            return Self::zeros(deg);
        };
        let shift = k * count;
        let scale =
            self[k].clone().pow(count) * r.clone().pow(k).pow(count / 2).pow(count - 1 + count % 2);
        let n = deg - shift;
        let mut log = (self >> k).log(n);
        let rm = r.clone().pow(count);
        let (mut a, mut b) = (T::one(), T::one());
        let mut product = T::one();
        let mut factors = Vec::with_capacity(n - 1);
        for x in log.iter_mut().skip(1) {
            a *= &r;
            b *= &rm;
            if a.is_one() {
                *x *= T::from(count);
            } else {
                *x *= (b.clone() - T::one()) * &product;
                product *= a.clone() - T::one();
            }
            factors.push(a.clone());
        }
        let mut inverse = T::one() / product;
        for (x, a) in log.iter_mut().skip(1).zip(factors).rev() {
            if !a.is_one() {
                *x *= &inverse;
                inverse *= a - T::one();
            }
        }
        (log.exp(n) * scale) << shift
    }

    /// Product of (a + bx)^k modulo x^deg for triples (a, b, k) over a
    /// prime field of characteristic at least deg. Negative k requires nonzero a.
    pub fn product_linear_powers<I>(factors: I, deg: usize) -> Self
    where
        I: IntoIterator<Item = (T, T, isize)>,
        T: From<isize>,
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if deg == 0 {
            return Self::zero();
        }
        let mut shift = 0;
        let mut scale = T::one();
        let mut product = T::one();
        let mut constants = Vec::new();
        let mut points = Vec::new();
        let mut weights = Vec::new();
        let mut denominator = T::one();
        for (a, b, k) in factors {
            if k == 0 {
                continue;
            }
            if a.is_zero() {
                assert!(k > 0);
                let k = k as usize;
                if k >= deg - shift {
                    return Self::zeros(deg);
                }
                shift += k;
                scale *= b.pow(k);
            } else {
                if k < 0 {
                    denominator *= a.clone().pow(k.unsigned_abs());
                } else {
                    scale *= a.clone().pow(k as usize);
                }
                if !b.is_zero() {
                    weights.push(T::from(k));
                    points.push(-b * &product);
                    product *= &a;
                    constants.push(a);
                }
            }
        }
        let reciprocal = T::one() / (product.clone() * &denominator);
        scale *= product * &reciprocal;
        let mut inverse = reciprocal * denominator;
        for ((w, x), a) in weights.iter_mut().zip(&mut points).zip(constants).rev() {
            *x *= &inverse;
            *w *= -x.clone();
            inverse *= a;
        }
        let n = deg - shift;
        let log = Self::linear_fractions(points, weights, n - 1).integral();
        (log.exp(n) * scale) << shift
    }

    /// Product of 1 - a_i b_j x modulo x^deg given the products of
    /// 1 - a_i x and 1 - b_j x. Both inputs must have constant term one
    /// and (deg-1)! must be invertible.
    pub fn composed_product(&self, other: &Self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if deg <= 1 {
            return Self::one().resized(deg);
        }
        let mut a = self.log_derivative(deg);
        let b = other.log_derivative(deg);
        for (x, y) in a.iter_mut().zip(b) {
            *x *= -y;
        }
        a.integral().exp(deg)
    }

    /// As composed_product, with factors 1 - (a_i + b_j) x.
    /// Each trailing zero in an input counts as a zero root.
    pub fn composed_sum(&self, other: &Self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if deg <= 1 {
            return Self::one().resized(deg);
        }
        let table = T::memorized_factorial(deg - 1);
        let egf = |f: &Self| {
            let mut a = f.log_derivative(deg);
            a.data.insert(0, -T::from(f.length() - 1));
            for (x, y) in a.iter_mut().zip(T::memorized_inv_fact(&table)) {
                *x *= y;
            }
            a
        };
        let mut log = (egf(self) * egf(other)).prefix(deg);
        log[0] = T::zero();
        for (x, y) in log.iter_mut().skip(1).zip(T::memorized_fact(&table)) {
            *x *= -y.clone();
        }
        log.exp(deg)
    }

    // Coefficient k-1 of f'/f is the negative k-th power sum.
    fn log_derivative(&self, deg: usize) -> Self {
        debug_assert!(self[0].is_one());
        self.prefix_ref(deg)
            .diff()
            .quotient_prefix(self, deg - 1)
            .resized(deg - 1)
    }

    // Sum of w/(1-px) modulo x^deg.
    fn linear_fractions(points: Vec<T>, weights: Vec<T>, deg: usize) -> Self {
        // SAFETY: the dispatch checks AVX2.
        crate::avx_helper!(@dispatch_avx2;
            unsafe { Self::linear_fractions_avx2(points, weights, deg) },
            Self::linear_fractions_inner(points, weights, deg)
        )
    }

    crate::avx_helper!(@versions _, linear_fractions_avx2;
        (points: Vec<T>, weights: Vec<T>, deg: usize) -> Self {
            Self::linear_fractions_inner(points, weights, deg)
        }
    );

    #[inline(always)]
    fn linear_fractions_inner(points: Vec<T>, weights: Vec<T>, deg: usize) -> Self {
        if deg <= 160 {
            return Self::power_sums(points, weights, deg);
        }
        let n = points.len();
        let (p, q) = if let Some(width) = Self::product_tree_width(n) {
            let (tree, product) = Self::batched_product_tree::<4, false>(&points, width);
            let p = Self::weighted_numerator(&points, weights, tree, Vec::new());
            // Reversal changes X-p into 1-pX, including p=0 and repeated p.
            (
                p.reversed(),
                Self::from_vec(product).reversed().prefix(n + 1),
            )
        } else {
            Self::fraction_sum(&points, &weights, deg)
        };
        p.quotient_prefix(&q, deg)
    }

    #[inline(always)]
    fn power_sums(mut points: Vec<T>, mut weights: Vec<T>, deg: usize) -> Self {
        const LANES: usize = 32;
        const ROWS: usize = 64;
        points.resize(points.len().next_multiple_of(LANES), T::zero());
        weights.resize(points.len(), T::zero());
        let (points, _) = points.as_chunks::<LANES>();
        let (weights, _) = weights.as_chunks_mut::<LANES>();
        let mut out = Self::zeros(deg);
        let mut sums = vec![T::zero(); LANES * deg.min(ROWS)];
        for out in out.data.chunks_mut(ROWS) {
            let sums = &mut sums[..LANES * out.len()];
            sums.fill(T::zero());
            let (rows, _) = sums.as_chunks_mut::<LANES>();
            for (weights, points) in weights.iter_mut().zip(points) {
                for row in rows.iter_mut() {
                    for j in 0..LANES {
                        row[j] += &weights[j];
                        weights[j] *= &points[j];
                    }
                }
            }
            for (x, row) in out.iter_mut().zip(rows) {
                let mut half = LANES / 2;
                while half > 0 {
                    for j in 0..half {
                        let t = row[j + half].clone();
                        row[j] += t;
                    }
                    half /= 2;
                }
                *x = row[0].clone();
            }
        }
        out
    }

    fn fraction_sum(points: &[T], weights: &[T], deg: usize) -> (Self, Self) {
        let blocks = points.chunks(16).zip(weights.chunks(16));
        let fractions = blocks.map(|(points, weights)| {
            let mut p = Self::zeros(points.len());
            let mut q = Self::zeros(points.len() + 1);
            q[0] = T::one();
            for (i, (x, w)) in points.iter().zip(weights).enumerate() {
                for j in (1..=i).rev() {
                    let t = q[j].clone() * w - p[j - 1].clone() * x;
                    p[j] += t;
                }
                p[0] += w;
                for j in (1..=i + 1).rev() {
                    let t = q[j - 1].clone() * x;
                    q[j] -= t;
                }
            }
            (p, q)
        });
        Self::sum_all_rational(fractions, deg)
    }

    fn scale_variable(&mut self, a: &T) {
        let mut power = T::one();
        for x in &mut self.data {
            *x *= &power;
            power *= a;
        }
    }

    fn count_sums<const MULTI: bool>(&self, deg: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let mut f = Self::zeros(deg);
        // In x(log F)' the contribution of i is i a_i at its multiples,
        // with alternating signs for log(1 + x^i).
        for (i, a) in self.iter().take(deg).enumerate().skip(1) {
            if !a.is_zero() {
                let weight = T::from(i) * a;
                for (j, x) in f.data[i..].iter_mut().step_by(i).enumerate() {
                    if MULTI || j.is_multiple_of(2) {
                        *x += &weight;
                    } else {
                        *x -= &weight;
                    }
                }
            }
        }
        if deg != 0 {
            Self::divide_degrees(&mut f.data[1..], 1);
        }
        f.exp(deg)
    }

    fn stirling_column<const FIRST: bool>(n: usize, k: usize) -> Self
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if k == 0 {
            return Self::one().resized(n + 1);
        }
        let len = n - k + 1;
        if !FIRST && (k - 1).saturating_mul(len) <= 128 {
            // Start with S(j+1, 1) = 1. Each column divides the previous one by 1-ix.
            let mut data = vec![T::one(); len];
            for i in 2..=k {
                let c = T::from(i);
                for j in 1..len {
                    let term = data[j - 1].clone() * &c;
                    data[j] += term;
                }
            }
            return Self::from_vec(data);
        }
        let size = len.next_power_of_two();
        if !FIRST && len > Self::POW_DIRECT && k <= size.min(C::MAX_CYCLIC_LEN) {
            // Reversing the falling factorial of degree k+1 gives
            // (1-x)...(1-kx), the denominator of the ordinary generating function.
            let q = Self::stirling_first(k + 1).reversed().prefix(k + 1);
            // Within the transform limit, only cyclic convolution can use block
            // division for a short denominator.
            // Beyond the transform limit quotient_prefix also handles the tail.
            if (!C::CYCLIC || k > size / 2) && len <= C::MAX_CYCLIC_LEN {
                return q.inv(len);
            }
            return Self::one().quotient_prefix(&q, len);
        }
        let f = T::memorized_factorial(n);
        let inv_fact = T::memorized_inv_fact(&f);
        // Remove x^k from log(1+x)^k / k! or (exp(x)-1)^k / k!.
        let series = if FIRST {
            (1..=len)
                .map(|i| T::memorized_inv(&f, i))
                .collect::<Self>()
                .parity_inversion()
        } else {
            Self::from_vec(inv_fact[1..=len].to_vec())
        };
        let mut result = series.pow(k, len);
        for (x, c) in result.iter_mut().zip(&T::memorized_fact(&f)[k..]) {
            *x *= c.clone() * &inv_fact[k];
        }
        result
    }
}

impl<T, C> FormalPowerSeries<T, C>
where
    C: ConvolveSteps<T = Vec<T>>,
{
    /// All full overlaps: b[i] = sum_j self[i+j] a[j].
    /// An empty kernel gives self.length() + 1 zeros.
    pub fn middle_product(self, a: Self) -> Self
    where
        T: Zero + Clone + AddAssign + Mul<Output = T>,
    {
        self.middle_product_inner::<false>(a)
    }

    fn middle_product_inner<const REVERSED: bool>(self, a: Self) -> Self
    where
        T: Zero + Clone + AddAssign + Mul<Output = T>,
    {
        let (n, m) = (self.length(), a.length());
        if m == 0 {
            return Self::zeros(n + 1);
        }
        if n < m {
            return Self::zero();
        }
        if n <= 64 || m <= 6 || n - m < 4 {
            let mut result = Self::zeros(n - m + 1);
            for (i, b) in a.iter().enumerate() {
                let i = if REVERSED { m - 1 - i } else { i };
                for (x, y) in result.iter_mut().zip(&self.data[i..]) {
                    *x += y.clone() * b.clone();
                }
            }
            return result;
        }
        let a = if REVERSED { a } else { a.reversed() }.data;
        if n > C::MAX_CYCLIC_LEN {
            let mut product = C::convolve(self.data, a);
            product.truncate(n);
            product.drain(..m - 1);
            return Self::from_vec(product);
        }
        // All coefficients that wrap around land strictly before m - 1.
        let mut f = C::transform(self.data, n);
        C::multiply(&mut f, &C::transform(a, n));
        let mut product = C::inverse_transform(f, n);
        product.drain(..m - 1);
        Self::from_vec(product)
    }
}

impl<T, C> FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: ConvolveSteps<T = Vec<T>>,
{
    /// Coefficients of self / q in the half-open range. q[0] must be a unit.
    pub fn quotient_range(self, mut q: Self, range: Range<usize>) -> Self {
        let count = range.len();
        if count == 0 || self.data.is_empty() {
            return Self::zeros(count);
        }
        q.trim_tail_zeros();
        let d = q.length() - 1;
        if d == 0 {
            return (self >> range.start).resized(count) / q[0].clone();
        }
        let start = range
            .start
            .saturating_sub(self.length() - 1)
            .min(usize::MAX - (d - 1));
        let skip = range.start - start;
        if start == 0 {
            return self.quotient_prefix(&q, range.end) >> skip;
        }
        // A window of d coefficients determines the entire tail of 1/q.
        let window = q.clone().bostan_mori_msb(start + (d - 1));
        let numerator = (window * &q).prefix(d);
        (self * numerator).quotient_prefix(&q, skip + count) >> skip
    }

    /// Consecutive terms with characteristic series 1 - c_1 x - c_2 x^2 - ...
    /// and at least as many initial terms as the order.
    pub fn consecutive_terms_of_linear_recurrence(self, a: Vec<T>, range: Range<usize>) -> Vec<T> {
        if range.end <= a.len() {
            return a[range].to_vec();
        }
        let n = a.len();
        let p = (Self::from_vec(a) * &self).prefix(n);
        p.quotient_range(self, range).data
    }

    /// Polynomial g of length n + 1 with g(0) = 0 and g(x + 1) - g(x) = self(x).
    /// Sums self(i) for 0 <= i < x. For powers on 1 <= i <= x, use faulhaber.
    /// Factorials through n must be units.
    pub fn polynomial_prefix_sum(mut self) -> Self {
        let n = self.length();
        let f = T::memorized_factorial(n);
        let inv = T::memorized_inv_fact(&f);
        for (x, a) in self.iter_mut().zip(T::memorized_fact(&f)) {
            *x *= a;
        }
        // After reversing and scaling by factorials, the difference operator
        // is multiplication by (exp(x) - 1) / x on the nonconstant part.
        let divisor = Self::from_vec(inv[1..].to_vec());
        let mut result = self.reversed().quotient_prefix(&divisor, n);
        for (x, a) in result.iter_mut().rev().zip(&inv[1..]) {
            *x *= a;
        }
        result.data.push(T::zero());
        result.reversed()
    }

    /// Coefficients of sum_{i=1}^x i^k, including the zero constant.
    /// Unlike polynomial_prefix_sum, this includes x and excludes 0.
    /// (k + 1)! must be a unit.
    pub fn faulhaber(k: usize) -> Self {
        if k == 0 {
            return Self::from_vec(vec![T::zero(), T::one()]);
        }
        let f = T::memorized_factorial(k + 1);
        let inv = T::memorized_inv_fact(&f);
        let scale = &T::memorized_fact(&f)[k];
        let even = Self::even_bernoulli(&inv[..k + 2 - k % 2]);
        let mut result = Self::zeros(k + 2);
        let mut weight = scale.clone();
        let half = inv[2].clone();
        let quarter = half.clone() * &half;
        for (i, x) in even.into_iter().enumerate() {
            let j = k + 1 - 2 * i;
            result[j] = x * &weight * &inv[j];
            weight *= &quarter;
        }
        result[k] = half;
        result
    }

    /// Converts f(0), ..., f(n - 1) to coefficients of the falling factorials.
    /// (n - 1)! must be a unit.
    pub fn from_samples_to_falling_factorial(mut values: Vec<T>) -> Self {
        let n = values.len();
        let f = T::memorized_factorial(n.saturating_sub(1));
        let inv = T::memorized_inv_fact(&f);
        for (x, a) in values.iter_mut().zip(inv) {
            *x *= a;
        }
        (Self::from_vec(values) * Self::from_vec(inv.to_vec()).parity_inversion()).prefix(n)
    }

    /// Evaluates falling factorial coefficients at 0, ..., n - 1.
    /// (n - 1)! must be a unit.
    pub fn falling_factorial_to_samples(self) -> Vec<T> {
        let n = self.length();
        let f = T::memorized_factorial(n.saturating_sub(1));
        let mut result = (self * Self::from_vec(T::memorized_inv_fact(&f).to_vec())).prefix(n);
        for (x, a) in result.iter_mut().zip(T::memorized_fact(&f)) {
            *x *= a;
        }
        result.data
    }

    /// Coefficients in the basis prod_{j<i} (x - points[j]).
    /// One point per coefficient, with repetitions allowed.
    pub fn into_newton_basis(self, points: &[T]) -> Vec<T> {
        assert_eq!(self.length(), points.len());
        // SAFETY: the dispatch checks AVX2.
        crate::avx_helper!(@dispatch_avx2;
            unsafe { self.newton_avx2(points) },
            self.newton_inner(points)
        )
    }

    /// Product of a[i] - a[j] over i < j, including repeated points.
    pub fn product_of_differences(a: &[T]) -> T
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        if a.len() <= 6 {
            let mut result = T::one();
            for (i, x) in a.iter().enumerate() {
                for y in &a[i + 1..] {
                    result *= x.clone() - y;
                }
            }
            return result;
        }
        let direct = if C::CYCLIC { 800 } else { 1536 };
        if a.len() <= direct || a.len().div_ceil(2) > C::MAX_CYCLIC_LEN {
            let mut products: [_; 32] = std::array::from_fn(|_| T::one());
            for (i, x) in a.iter().enumerate() {
                let (rows, tail) = a[i + 1..].as_chunks::<32>();
                for row in rows {
                    for (p, y) in products.iter_mut().zip(row) {
                        *p *= x.clone() - y;
                    }
                }
                for (p, y) in products.iter_mut().zip(tail) {
                    *p *= x.clone() - y;
                }
            }
            let mut result = T::one();
            for p in products.into_iter().take(a.len() - 1) {
                result *= p;
            }
            return result;
        }
        let (l, r) = a.split_at(a.len() / 2);
        let product = Self::product_all(r.iter().map(|x| [-x.clone(), T::one()]), r.len() + 1);
        let mut result = Self::product_of_differences(l) * Self::product_of_differences(r);
        for x in product.multipoint_evaluation(l) {
            result *= x;
        }
        result
    }

    // x / (exp(x) - 1) + x/2 = cosh(x/2) / (sinh(x/2) / (x/2)).
    // Return 4^i B_{2i} / (2i)! before the caller's final scaling.
    fn even_bernoulli(inv: &[T]) -> Self {
        let a: Self = inv.iter().step_by(2).cloned().collect();
        let b: Self = inv.iter().skip(1).step_by(2).cloned().collect();
        a.quotient_prefix(&b, inv.len() / 2)
    }

    crate::avx_helper!(@versions _, newton_avx2;
        (self, points: &[T]) -> Vec<T> {
            self.newton_inner(points)
        }
    );

    #[inline(always)]
    fn newton_inner(self, points: &[T]) -> Vec<T> {
        let n = points.len();
        if let Some(width) = Self::product_tree_width(n) {
            let size = n.next_power_of_two();
            let rows = size / width;
            let mut columns = vec![T::zero(); size];
            for (j, xs) in points.chunks(rows).enumerate() {
                for (out, x) in columns[j..].iter_mut().step_by(width).zip(xs) {
                    *out = x.clone();
                }
            }
            const BASE: usize = 4;
            let (tree, product) = Self::batched_product_tree::<BASE, true>(&columns, width);
            let (mut values, mut windows) = self.tree_root(product);
            Self::descend_newton(&mut values, &tree.top, &tree.upper, 0, 1, &mut windows);
            for (j, row) in values.chunks_exact(rows).enumerate() {
                for (x, y) in windows[j..].iter_mut().step_by(width).zip(row) {
                    *x = y.clone();
                }
            }
            Self::descend_newton(
                &mut windows,
                &tree.lanes,
                &tree.lower,
                0,
                width,
                &mut values,
            );
            let leaf = BASE * width;
            for (block, xs) in windows
                .chunks_exact_mut(leaf)
                .zip(columns.chunks_exact(leaf))
            {
                for i in (1..BASE).rev() {
                    let factors = &xs[i * width..(i + 1) * width];
                    for j in 0..i {
                        let (low, high) = block.split_at_mut((j + 1) * width);
                        for ((x, y), p) in low[j * width..].iter_mut().zip(high).zip(factors) {
                            *x -= y.clone() * p;
                        }
                    }
                }
            }
            for (j, column) in values.chunks_exact_mut(rows).enumerate() {
                for (x, y) in column.iter_mut().zip(windows[j..].iter().step_by(width)) {
                    *x = y.clone();
                }
            }
            values.truncate(n);
            return values;
        }
        let mut data = self.data;
        Self::newton_coefficients(&mut data, points);
        data
    }

    fn descend_newton(
        values: &mut [T],
        tree: &[T],
        layers: &[Range<usize>],
        index: usize,
        width: usize,
        work: &mut [T],
    ) {
        let Some((layer, lower)) = layers.split_last() else {
            return;
        };
        let degree = values.len();
        let half = degree / 2;
        // Divided differences of the right half already include all earlier
        // factors. Cancel only the right product to get the left half.
        let scratch = &mut work[..degree];
        scratch.clone_from_slice(values);
        C::transform_interleaved(scratch, width, false);
        C::multiply_interleaved(
            scratch,
            &tree[layer.clone()][index * degree..][..degree],
            width,
        );
        C::transform_interleaved(scratch, width, true);
        values[..half].clone_from_slice(&scratch[half..]);
        for (i, child) in values.chunks_exact_mut(half).enumerate() {
            Self::descend_newton(child, tree, lower, 2 * index + i, width, work);
        }
    }

    fn newton_coefficients(data: &mut [T], points: &[T]) {
        let n = data.len();
        if n <= 96 || n > C::MAX_CYCLIC_LEN {
            for (i, p) in points.iter().enumerate() {
                for j in (i + 1..n).rev() {
                    let add = data[j].clone() * p;
                    data[j - 1] += add;
                }
            }
            return;
        }
        let mid = n / 2;
        let product = Self::product_all(
            points[..mid].iter().map(|x| [-x.clone(), T::one()]),
            mid + 1,
        );
        let (q, r) = Self::from_vec(data.to_vec()).div_rem(product);
        let (left, right) = data.split_at_mut(mid);
        left.clone_from_slice(&r.resized(mid).data);
        right.clone_from_slice(&q.resized(n - mid).data);
        Self::newton_coefficients(left, &points[..mid]);
        Self::newton_coefficients(right, &points[mid..]);
    }

    // Sum of weights[i] times the product with the i-th factor omitted.
    #[inline(always)]
    fn weighted_numerator<const BASE: usize>(
        points: &[T],
        weights: Vec<T>,
        tree: ProductTree<T, BASE>,
        mut polynomials: Vec<T>,
    ) -> Self {
        let n = points.len();
        let size = n.next_power_of_two();
        let width = tree.width;
        let leaf = BASE * width;
        polynomials.clear();
        polynomials.resize(size, T::zero());
        let mut quotient = vec![T::one(); width];
        for (((out, product), xs), ws) in polynomials
            .chunks_exact_mut(leaf)
            .zip(tree.products)
            .zip(points.chunks(leaf))
            .zip(weights.chunks(leaf))
        {
            for (row, weights) in xs.chunks(width).zip(ws.chunks(width)) {
                quotient.fill(T::one());
                for (q, w) in out[leaf - width..].iter_mut().zip(weights) {
                    *q += w;
                }
                for j in (0..BASE - 1).rev() {
                    let p = &product[(j + 1) * width..];
                    let block = &mut out[j * width..];
                    for i in 0..row.len() {
                        quotient[i] = quotient[i].clone() * &row[i] + &p[i];
                        block[i] += quotient[i].clone() * &weights[i];
                    }
                }
            }
        }
        let mut lanes = Vec::new();
        Self::ascend_interpolation(&polynomials, &tree.lanes, &tree.lower, width, &mut lanes);
        let mut top = weights;
        top.clear();
        top.reserve(size);
        for j in 0..width {
            top.extend(lanes[j..].iter().step_by(width).cloned());
        }
        let mut result = lanes;
        Self::ascend_interpolation(&top, &tree.top, &tree.upper, 1, &mut result);
        // Each padded leaf contributes a factor of x to the numerator.
        result.drain(..size - n);
        Self::from_vec(result)
    }

    fn ascend_interpolation(
        values: &[T],
        tree: &[T],
        layers: &[Range<usize>],
        width: usize,
        data: &mut Vec<T>,
    ) {
        let size = values.len();
        let base = size >> (layers.len() - 1);
        data.clear();
        data.reserve(2 * size);
        for (mut index, block) in values.chunks_exact(base / 2).enumerate() {
            let start = data.len();
            data.extend_from_slice(block);
            data.resize(start + base, T::zero());
            C::transform_interleaved(&mut data[start..], width, false);
            // Merge every subtree that this block completes.
            let mut degree = base;
            for layer in layers {
                if index % 2 == 0 {
                    break;
                }
                index /= 2;
                let start = data.len() - 2 * degree;
                let (left, right) = data[start..].split_at_mut(degree);
                if let Some(products) =
                    tree[layer.clone()].get(index * 2 * degree..(index + 1) * 2 * degree)
                {
                    C::multiply_interleaved(left, &products[degree..], width);
                    C::multiply_interleaved(right, &products[..degree], width);
                    for (x, y) in left.iter_mut().zip(&*right) {
                        *x += y;
                    }
                    if degree < size {
                        right.clone_from_slice(left);
                        C::transform_interleaved(right, width, true);
                        C::transform_interleaved_negacyclic(right, width, false);
                    }
                }
                degree *= 2;
            }
        }
        data.truncate(size);
        C::transform_interleaved(data, width, true);
    }

    fn product_tree_width(n: usize) -> Option<usize> {
        // At the root of each column the first transform must have at least
        // 64 entries, so doubling never changes from pointwise to block form.
        let width = C::max_interleaved_width().min(if n <= 512 { 8 } else { 32 });
        (width > 1 && n > 16 * width && n <= C::MAX_CYCLIC_LEN).then_some(width)
    }
}

impl<M, C> FormalPowerSeries<MInt<M>, C>
where
    M: MIntConvert<usize>,
    C: ConvolveSteps<T = Vec<MInt<M>>>,
{
    /// The length-n polynomial with f(points[i]) = values[i].
    /// Pairwise differences of points must be units.
    pub fn interpolate(points: &[MInt<M>], values: &[MInt<M>]) -> Self
    where
        C: NttReuse<T = Vec<MInt<M>>>,
        C::F: Clone,
    {
        let n = points.len();
        assert_eq!(n, values.len());
        if n <= 128 || n > C::MAX_CYCLIC_LEN {
            let mut product = vec![MInt::one(); n + 1];
            for (i, &x) in points.iter().enumerate() {
                for j in (1..=i).rev() {
                    product[j] = product[j - 1] - product[j] * x;
                }
                product[0] *= -x;
            }
            let mut result = Self::zeros(n);
            let mut quotient = vec![MInt::one(); n];
            for (&x, &y) in points.iter().zip(values) {
                // Synthetic division by X - x also evaluates the quotient at x.
                let mut derivative = MInt::one();
                for j in (1..n).rev() {
                    quotient[j - 1] = quotient[j] * x + product[j];
                    derivative = derivative * x + quotient[j - 1];
                }
                let weight = y / derivative;
                for (out, a) in result.iter_mut().zip(&quotient) {
                    *out += weight * a;
                }
            }
            return result;
        }
        if let Some(width) = Self::product_tree_width(n) {
            // SAFETY: the dispatch checks AVX2.
            return crate::avx_helper!(@dispatch_avx2;
                unsafe { Self::interpolate_avx2(points, values, width) },
                Self::interpolate_batched(points, values, width)
            );
        }
        let product = Self::product_all(points.iter().map(|&x| [-x, MInt::one()]), n + 1);
        let derivative = product.diff();
        let denominators = derivative.multipoint_evaluation(points);
        let mut weights = MInt::inv_batch(&denominators);
        for (w, y) in weights.iter_mut().zip(values) {
            *w *= y;
        }
        Self::fraction_sum(points, &weights, n).0.reversed()
    }

    /// Given f(0), ..., f(n - 1), returns f(c), ..., f(c + count - 1).
    /// The modulus must be prime, n at most the modulus and deg f < n.
    pub fn shift_of_sampling_points(values: &[MInt<M>], c: MInt<M>, count: usize) -> Vec<MInt<M>> {
        // SAFETY: the dispatch checks AVX2.
        crate::avx_helper!(@dispatch_avx2;
            unsafe { Self::shift_samples_avx2(values, c, count) },
            Self::shift_samples_inner(values, c, count)
        )
    }

    /// Interpolates f(a r^i) = values[i]. Pairwise differences must be units.
    pub fn interpolate_geometric(a: MInt<M>, r: MInt<M>, values: Vec<MInt<M>>) -> Self {
        // SAFETY: the dispatch checks AVX2.
        crate::avx_helper!(@dispatch_avx2;
            unsafe { Self::geometric_avx2(a, r, values) },
            Self::geometric_inner(a, r, values)
        )
    }

    crate::avx_helper!(@versions _, interpolate_avx2;
        (points: &[MInt<M>], values: &[MInt<M>], width: usize) -> Self {
            Self::interpolate_batched(points, values, width)
        }
    );

    #[inline(always)]
    fn interpolate_batched(points: &[MInt<M>], values: &[MInt<M>], width: usize) -> Self {
        let n = points.len();
        let size = n.next_power_of_two();
        const BASE: usize = 4;
        let (tree, product) = Self::batched_product_tree::<BASE, false>(points, width);
        let derivative = Self::from_vec(product[size - n..].to_vec()).diff();
        let denominators = derivative.evaluate_with_tree(points, &tree, product);
        // Independent prefix products shorten the dependency chain of batch inversion.
        let mut weights = Vec::with_capacity(n);
        let mut totals = [MInt::one(); 32];
        for row in denominators.chunks(32) {
            weights.extend_from_slice(&totals[..row.len()]);
            for (x, y) in totals.iter_mut().zip(row) {
                *x *= y;
            }
        }
        let mut inverse = MInt::inv_batch(&totals);
        for ((ws, xs), ys) in weights
            .chunks_mut(32)
            .zip(denominators.chunks(32))
            .zip(values.chunks(32))
            .rev()
        {
            for i in 0..ws.len() {
                ws[i] *= inverse[i] * ys[i];
                inverse[i] *= xs[i];
            }
        }
        Self::weighted_numerator(points, weights, tree, denominators)
    }

    crate::avx_helper!(@versions _, shift_samples_avx2;
        (values: &[MInt<M>], c: MInt<M>, count: usize) -> Vec<MInt<M>> {
            Self::shift_samples_inner(values, c, count)
        }
    );

    #[inline(always)]
    fn shift_samples_inner(values: &[MInt<M>], c: MInt<M>, count: usize) -> Vec<MInt<M>> {
        let n = values.len();
        if n == 0 || count == 0 {
            return vec![MInt::zero(); count];
        }
        let [_, inv_fact] = progression_products::<M, false>(n - 1, MInt::one());
        let len = n + count - 1;
        let first = c - MInt::from(n - 1);
        let modulus = M::mod_into();
        // Ignore poles in the barycentric formula and restore their samples below.
        let [mut prefix, inverse] = progression_products::<M, false>(len, first);
        let mut scale = prefix[n..].to_vec();
        for (x, y) in scale.iter_mut().zip(&inverse) {
            *x *= y;
        }
        prefix.truncate(len);
        for (x, y) in prefix.iter_mut().zip(&inverse[1..]) {
            *x *= y;
        }
        let mut weights: Self = values
            .iter()
            .zip(&inv_fact)
            .zip(inv_fact.iter().rev())
            .map(|((&x, &a), &b)| x * a * b)
            .collect();
        for x in weights.iter_mut().skip(n % 2).step_by(2) {
            *x = -*x;
        }
        let sums = Self::from_vec(prefix).middle_product_inner::<true>(weights);
        for (y, s) in scale.iter_mut().zip(sums) {
            *y *= s;
        }
        let mut offset = usize::from(c);
        let mut rest = &mut scale[..];
        while !rest.is_empty() {
            let len = rest.len().min(modulus - offset);
            if offset < n {
                let known = len.min(n - offset);
                rest[..known].copy_from_slice(&values[offset..offset + known]);
            }
            rest = &mut rest[len..];
            offset = 0;
        }
        scale
    }

    crate::avx_helper!(@versions _, geometric_avx2;
        (a: MInt<M>, r: MInt<M>, values: Vec<MInt<M>>) -> Self {
            Self::geometric_inner(a, r, values)
        }
    );

    #[inline(always)]
    fn geometric_inner(a: MInt<M>, r: MInt<M>, mut values: Vec<MInt<M>>) -> Self {
        let n = values.len();
        if n <= 1 {
            return Self::from_vec(values);
        }
        if n == 2 {
            let slope = (values[1] - values[0]) / (a * (r - MInt::one()));
            return Self::from_vec(vec![values[0] - a * slope, slope]);
        }
        // r^(ij) = L D L^t, L[i,j] = F[i]/(F[j] F[i-j]),
        // F[i] = product_{k=1}^i (r^k - 1), D[i] = F[i] r^binom(i,2).
        let inv_r = r.inv();
        let [mut fact, mut inv] = progression_products::<M, true>(n - 1, r);
        let mut kernel = vec![MInt::zero(); n];
        apply_chirp(&mut values, &mut inv, &mut kernel, -MInt::one(), r);
        let len = 2 * n - 1;
        let spectrum =
            (len <= C::MAX_CYCLIC_LEN).then(|| C::transform(std::mem::take(&mut kernel), len));
        let convolve = |data| {
            let Some(spectrum) = &spectrum else {
                let mut result = C::convolve(data, kernel.clone());
                result.truncate(n);
                return result;
            };
            let mut product = C::transform(data, len);
            C::multiply(&mut product, spectrum);
            C::inverse_transform(product, n)
        };
        let mut data = convolve(values);
        apply_chirp(&mut data, &mut fact, &mut [], MInt::one(), inv_r);
        data.reverse();
        let mut result = convolve(data);
        result.reverse();
        apply_chirp(&mut result, &mut inv, &mut [], a.inv(), MInt::one());
        Self::from_vec(result)
    }
}

struct ProductTree<T, const BASE: usize> {
    width: usize,
    products: Vec<Vec<T>>,
    top: Vec<T>,
    upper: Vec<Range<usize>>,
    lanes: Vec<T>,
    lower: Vec<Range<usize>>,
}

fn merge_by_length<A>(
    items: impl IntoIterator<Item = A>,
    length: impl Fn(&A) -> usize,
    merge: impl Fn(A, A) -> A,
) -> Option<A> {
    let mut bins = Vec::new();
    for mut item in items {
        loop {
            // Pair equal transform sizes, keeping constants separate.
            let degree = length(&item).saturating_sub(1);
            let index = if degree == 0 {
                0
            } else {
                degree.next_power_of_two().ilog2() as usize + 1
            };
            if index >= bins.len() {
                bins.resize_with(index + 1, || None);
            }
            if let Some(other) = bins[index].take() {
                item = merge(other, item);
            } else {
                bins[index] = Some(item);
                break;
            }
        }
    }
    bins.into_iter().flatten().reduce(merge)
}

struct Substitution<C>
where
    C: ConvolveSteps,
{
    n: usize,
    layers: Vec<(C::F, C::F)>,
    blocks: Vec<Vec<C::F>>,
}

impl<T, C> Substitution<C>
where
    T: FormalPowerSeriesCoefficient,
    C: NttReuse<T = Vec<T>>,
    C::F: Clone,
{
    // Pack Q(x,y) = y^w - x A(x,y) at x=y^w, with deg_y A < w.
    // The two signs of x give p and q after dividing by y^w.
    fn new(inner: &[T], deg: usize) -> Self {
        let n = deg.next_power_of_two();
        let mut layers = Vec::with_capacity(n.ilog2() as usize);
        let mut p: Vec<_> = inner
            .iter()
            .take(n)
            .skip(1)
            .cloned()
            .map(Neg::neg)
            .collect();
        p.resize(n, T::zero());
        p[0] += T::one();
        let mut blocks = Vec::new();
        C::reversion_norms(p, n, Some(&mut layers), Some(&mut blocks));
        Self { n, layers, blocks }
    }

    fn normalize(&self, mut v: Vec<T>) -> Vec<T> {
        if !C::MULTIPLE {
            let scale = T::one() / T::from(self.n >> self.blocks.len());
            for x in &mut v {
                *x *= &scale;
            }
        }
        v
    }

    // Differentiate the norm in direction x B(x). Its final negative derivative
    // divided by n is sum_j y^(n-1-j) [x^(n-1)] B(x) inner(x)^j.
    fn project(&self, b: &[T], deg: usize) -> Vec<T> {
        let n = self.n;
        let mut v = vec![T::zero(); n];
        v[n - deg..].clone_from_slice(&b[..deg]);
        for (level, (p, q)) in self.layers.iter().enumerate() {
            v = C::power_projection_step::<false>(v, p, q, 1 << level);
        }
        for layer in &self.blocks {
            let width = n / (layer.len() + 1);
            let spectra: Vec<_> = v
                .chunks_exact(width)
                .take(layer.len())
                .map(|x| C::transform_ntt(x.to_vec(), 2 * width))
                .collect();
            for (j, out) in v.chunks_exact_mut(2 * width).enumerate() {
                let mut sum = spectra[2 * j].clone();
                C::multiply_prefix(&mut sum, &layer[0]);
                for i in 1..=2 * j {
                    C::multiply_add(&mut sum, &spectra[2 * j - i], &layer[i]);
                }
                for (x, y) in out.iter_mut().zip(C::inverse_transform_ntt(sum, 2 * width)) {
                    *x += y;
                }
            }
        }
        v.reverse();
        v.truncate(deg);
        self.normalize(v)
    }

    fn compose(
        &self,
        outer: &FormalPowerSeries<T, C>,
        inner: &FormalPowerSeries<T, C>,
        deg: usize,
    ) -> FormalPowerSeries<T, C> {
        if self.n >= deg {
            return FormalPowerSeries::from_vec(self.apply(&outer.data, deg));
        }
        // At precision 2^k + 1, separate the constant to halve the transform length.
        let tail = self.apply(outer.data.get(1..).unwrap_or_default(), deg - 1);
        let mut out = Vec::with_capacity(deg);
        out.push(outer.coeff(0));
        if inner.length() > 1 {
            out.extend(
                C::convolve(tail, inner.data[1..deg.min(inner.length())].to_vec())
                    .into_iter()
                    .take(deg - 1),
            );
        }
        out.resize(deg, T::zero());
        FormalPowerSeries::from_vec(out)
    }

    // Transpose under [x^(n-1)] A B. Reversal exchanges even and odd blocks.
    fn apply(&self, outer: &[T], deg: usize) -> Vec<T> {
        let n = self.n;
        let mut v = outer[..outer.len().min(deg)].to_vec();
        v.resize(n, T::zero());
        for layer in self.blocks.iter().rev() {
            let width = n / (layer.len() + 1);
            let spectra: Vec<_> = v
                .chunks_exact(2 * width)
                .map(|a| C::transform_ntt(a.to_vec(), 2 * width))
                .collect();
            // Only the upper half of each cyclic product contributes after transposition.
            for (j, out) in v.chunks_exact_mut(width).enumerate().skip(1) {
                let mut sum = spectra[0].clone();
                C::multiply_prefix(&mut sum, &layer[j - 1]);
                for i in 1..=(j - 1) / 2 {
                    C::multiply_add(&mut sum, &spectra[i], &layer[j - 1 - 2 * i]);
                }
                let t = C::inverse_transform_ntt(sum, 2 * width);
                for (x, y) in out.iter_mut().zip(&t[width..]) {
                    *x += y;
                }
            }
        }
        for (level, (p, q)) in self.layers.iter().enumerate().rev() {
            v = C::power_projection_step::<true>(v, p, q, 1 << level);
        }
        v.truncate(deg);
        self.normalize(v)
    }
}

impl<T, C> FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: NttReuse<T = Vec<T>>,
    C::F: Clone,
{
    // Substitution by x+x^d w, or its inverse via Lagrange inversion.
    fn translate(
        &self,
        d: usize,
        w: &Self,
        n: usize,
        inverse: Option<&MemorizedFactorial<T::Base>>,
    ) -> Self {
        let mut out = self.prefix_ref(n).resized(n);
        let mut derivative = self.prefix_ref(n).diff();
        let mut power = w.prefix_ref(n - d);
        let mut factorial = T::one();
        for j in 1.. {
            let pos = if inverse.is_some() {
                1 + j * (d - 1)
            } else {
                j * d
            };
            if pos >= n || derivative.length() == 0 {
                break;
            }
            let len = n - pos;
            if j > 1 {
                power = (power.prefix(len) * w.prefix_ref(len)).prefix(len);
                if inverse.is_none() {
                    derivative = derivative.diff();
                }
            }
            factorial /= T::from(j);
            let term = derivative.prefix_ref(len) * power.prefix_ref(len);
            if let Some(table) = inverse {
                let mut factor = if j % 2 == 0 {
                    factorial.clone()
                } else {
                    -factorial.clone()
                };
                for r in 1..j {
                    factor *= T::from(pos + r);
                }
                for (i, (x, y)) in out.data[pos..].iter_mut().zip(term).enumerate() {
                    *x += y * &factor;
                    if i + 1 < len {
                        factor *= T::from(pos + i + j) * T::memorized_inv(table, pos + i + 1);
                    }
                }
            } else {
                for (x, y) in out.data[pos..].iter_mut().zip(term) {
                    *x += y * &factorial;
                }
            }
        }
        out
    }

    // Lagrange inversion with the same denominator transforms as forward substitution.
    fn undo_substitution(&self, h: &Self, n: usize, plan: &Substitution<C>) -> Self {
        let d = n - 1;
        let power = (h >> 1).pow((-T::from(d)).into(), d);
        let weight = (self.prefix_ref(n).diff() * power).resized(d);
        let mut projection = plan.project(&weight.data, d);
        projection.reverse();
        let mut result = Self::from_vec(projection).integral();
        result[0] = self.coeff(0);
        result
    }
}

// The derivation c x^(g+1)/(1+nu x^g) d/dx.
struct NormalDerivation<T> {
    g: usize,
    c: T,
    nu: T,
}

impl<T> NormalDerivation<T>
where
    T: FormalPowerSeriesCoefficient,
{
    fn apply<C>(&self, b: &FormalPowerSeries<T, C>, f: &[T]) -> FormalPowerSeries<T, C>
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let n = b.length();
        let mut result = FormalPowerSeries::zeros(n);
        let mut kernel = f[..f.len().min(n.div_ceil(self.g))].to_vec();
        kernel.resize(n.div_ceil(self.g), T::zero());
        for start in 0..self.g.min(n) {
            let input: Vec<_> = b.data[start..].iter().step_by(self.g).cloned().collect();
            let (out, _) = self.solve_residue::<C>(start, &input, &kernel, &[]);
            for (x, y) in result.data[start..].iter_mut().step_by(self.g).zip(out) {
                *x = y;
            }
        }
        result
    }

    fn solve_residue<C>(&self, start: usize, b: &[T], f: &[T], weights: &[T]) -> (Vec<T>, Vec<T>)
    where
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let n = b.len();
        let mut solver = RecurrenceSolver::<T, C> {
            derivation: self,
            start,
            b,
            f,
            weights,
            spectra: (0..=n.next_power_of_two().ilog2()).map(|_| None).collect(),
        };
        let mut out = vec![T::zero(); n];
        let initial: Vec<_> = f[..n].iter().map(|x| b[0].clone() * x).collect();
        let mut transfer = solver.solve_range(0, &mut out, &initial);
        for (x, y) in transfer.u.iter_mut().zip(transfer.v) {
            *x = x.clone() * &b[0] + y;
        }
        (out, transfer.u)
    }
}

struct RecurrenceSolver<'a, T, C>
where
    C: ConvolveSteps,
{
    derivation: &'a NormalDerivation<T>,
    start: usize,
    b: &'a [T],
    f: &'a [T],
    weights: &'a [T],
    spectra: Vec<Option<C::F>>,
}

// The state R maps to A R + B. The weighted sum over this interval is U R + V.
struct RangeTransfer<T> {
    a: Vec<T>,
    b: Vec<T>,
    u: Vec<T>,
    v: Vec<T>,
}

impl<T, C> RecurrenceSolver<'_, T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: NttReuse<T = Vec<T>>,
    C::F: Clone,
{
    fn solve_range(&mut self, l: usize, out: &mut [T], p: &[T]) -> RangeTransfer<T> {
        let n = out.len();
        let observe = !self.weights.is_empty();
        if n <= 16 {
            let NormalDerivation { g, c, nu } = self.derivation;
            let mut a = vec![T::zero(); n + 1];
            let mut b = vec![T::zero(); n];
            let mut u = vec![T::zero(); if observe { n } else { 0 }];
            let mut v = u.clone();
            a[0] = T::one();
            for (i, y) in out.iter_mut().enumerate() {
                let k = l + i;
                for j in 0..=i {
                    *y += p[j].clone() * &a[j] + self.f[j].clone() * &b[j];
                    if observe {
                        u[j] += self.weights[k].clone() * &a[j];
                        v[j] += self.weights[k].clone() * &b[j];
                    }
                }
                if k + 1 == self.b.len() {
                    break;
                }
                // R_(k+1) = (c (start+kg) t - nu) R_k + b_(k+1) + nu b_k.
                let m = T::from(self.start + k * g) * c;
                for j in (1..=i + 1).rev() {
                    a[j] = m.clone() * &a[j - 1] - nu.clone() * &a[j];
                }
                for j in (1..=i).rev() {
                    b[j] = m.clone() * &b[j - 1] - nu.clone() * &b[j];
                }
                a[0] *= -nu.clone();
                b[0] = self.b[k + 1].clone() + nu.clone() * (self.b[k].clone() - &b[0]);
            }
            return RangeTransfer { a, b, u, v };
        }
        let size = n.next_power_of_two();
        let half = size / 2;
        let (left, right) = out.split_at_mut(half);
        let mut transfer = self.solve_range(l, left, &p[..half]);
        let lead = transfer.a[half].clone();
        let a = C::transform_ntt(std::mem::take(&mut transfer.a), size);
        let b = C::transform_ntt(std::mem::take(&mut transfer.b), size);
        let reversed = |v: &[T]| {
            let mut t = v[..v.len().min(size)].to_vec();
            t.resize(size, T::zero());
            t.reverse();
            C::transform_ntt(t, size)
        };
        let f = self.spectra[size.ilog2() as usize].get_or_insert_with(|| reversed(self.f));
        let mut product = reversed(p);
        C::multiply_prefix(&mut product, &a);
        C::multiply_add(&mut product, f, &b);
        let mut mid = C::inverse_transform_ntt(product, size);
        mid.reverse();
        let next = self.solve_range(l + half, right, &mid[..n - half]);
        let merge = |factor: Vec<T>, mut x: Vec<T>, mut y: Vec<T>, len: usize| {
            let top = if len > size {
                lead.clone() * &factor[half]
            } else {
                T::zero()
            };
            let mut t = C::transform_ntt(factor, size);
            let mut s = t.clone();
            C::multiply_prefix(&mut t, &a);
            C::multiply_prefix(&mut s, &b);
            x.resize(len, T::zero());
            y.resize(n, T::zero());
            for (x, z) in x.iter_mut().zip(C::inverse_transform_ntt(t, len.min(size))) {
                *x += z;
            }
            for (y, z) in y.iter_mut().zip(C::inverse_transform_ntt(s, n)) {
                *y += z;
            }
            if len > size {
                x[0] -= &top;
                x[size] = top;
            }
            (x, y)
        };
        if l + n < self.b.len() {
            (transfer.a, transfer.b) = merge(next.a, vec![], next.b, n + 1);
        }
        if observe {
            (transfer.u, transfer.v) = merge(next.u, transfer.u, transfer.v, n);
            for (x, y) in transfer.v.iter_mut().zip(next.v) {
                *x += y;
            }
        }
        transfer
    }
}

enum NormalForm<T, C> {
    Derivation(NormalDerivation<T>),
    Rotation(Option<(usize, FormalPowerSeries<T, C>)>),
}

// With a = f[1], powers[i] = a^i and inverse_divisors[i] = 1/(a^i-1), or zero where
// a^i = 1. period is the least positive i with a^i = 1, or the precision if none.
struct CompositionalPowerSolver<'a, T, C>
where
    T: FormalPowerSeriesCoefficient,
{
    f: &'a FormalPowerSeries<T, C>,
    period: usize,
    powers: Vec<T>,
    inverse_divisors: Vec<T>,
    factorial: MemorizedFactorial<T::Base>,
    kernels: Vec<Vec<T>>,
}

impl<T, C> CompositionalPowerSolver<'_, T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: NttReuse<T = Vec<T>>,
    C::F: Clone,
{
    fn solve(&mut self, k: usize, n: usize) -> (FormalPowerSeries<T, C>, Vec<T>) {
        let base = 2.max(1 + (n - 1).next_power_of_two() / 4);
        let (anchor, form) = self.normal_form(base);
        let (derivation, mut tail) = match form {
            NormalForm::Derivation(derivation) => (Some(derivation), None),
            NormalForm::Rotation(tail) => (None, tail),
        };
        // Keep J = anchor o T. Only T changes at high precision.
        let plan = Substitution::<C>::new(&anchor.data, n - 1);
        let image = plan.compose(self.f, &anchor, n);
        let d = base - derivation.as_ref().map_or(0, |m| m.g);
        let mut change = FormalPowerSeries::<T, C>::zeros(n - d);
        let mut j = anchor.clone();
        let mut m = base;
        while m < n {
            let t = if let Some(derivation) = &derivation {
                Self::next_precision(n, m, derivation.g + 1)
            } else {
                n.min(m + tail.as_ref().map_or(m - 1, |(r, _)| r - 1))
            };
            let lhs = if m == base {
                image.prefix_ref(t)
            } else {
                image.translate(d, &change, t, None)
            };
            j = if m == base {
                anchor.clone().resized(t)
            } else {
                anchor.translate(d, &change, t, None)
            };
            let mut rhs = j.clone();
            rhs.scale_variable(&self.f[1]);
            let (pos, fix) = if let Some(derivation) = &derivation {
                rhs = derivation.apply(&rhs, T::memorized_inv_fact(&self.factorial));
                let diff = Self::residual(lhs, rhs, m, t);
                (m - derivation.g, self.correction(derivation, diff, m, t))
            } else {
                if let Some((r, s)) = &tail {
                    rhs = rhs.translate(*r, s, t, None);
                }
                let mut diff = Self::residual(lhs, rhs, m, t);
                for (i, x) in diff.iter_mut().enumerate() {
                    let h = m + i;
                    if self.powers[h - 1] == T::one() && !x.is_zero() {
                        let (r, s) =
                            tail.get_or_insert_with(|| (h, FormalPowerSeries::zeros(n - h)));
                        s.resize(n - *r);
                        s[h - *r] = x.clone();
                    }
                    *x *= &self.inverse_divisors[h - 1];
                }
                (m, diff)
            };
            if t == n {
                j = j.translate(pos, &fix, n, None);
            }
            if m == base {
                change.data[..t - d].clone_from_slice(&fix.data);
            } else {
                let mut shifted = change.prefix_ref(t - d) << d;
                shifted[1] = T::one();
                let next = shifted.translate(pos, &fix, t, None);
                change.data[..t - d].clone_from_slice(&next.data[d..]);
            }
            m = t;
        }
        let unit = (&j >> 1).pow((-T::from(n - 1)).into(), n - 1);
        let scale = T::memorized_inv(&self.factorial, n - 1);
        let weights: Vec<_> = (0..n)
            .map(|i| T::from(i) * unit.coeff(n - 1 - i) * &scale)
            .collect();
        let (h, col) = if let Some(derivation) = &derivation {
            self.derivation_output(j, derivation, k, &weights)
        } else {
            self.rotation_output(j, tail, k, &weights)
        };
        let row = h
            .translate(d, &change, n, Some(&self.factorial))
            .undo_substitution(&anchor, n, &plan);
        (row, col)
    }

    fn next_precision(mut t: usize, m: usize, offset: usize) -> usize {
        while (t + offset).div_ceil(2) > m {
            t = (t + offset).div_ceil(2);
        }
        t
    }

    fn residual(
        lhs: FormalPowerSeries<T, C>,
        rhs: FormalPowerSeries<T, C>,
        m: usize,
        t: usize,
    ) -> FormalPowerSeries<T, C> {
        let diff: FormalPowerSeries<T, C> = (m..t).map(|i| lhs[i].clone() - rhs.coeff(i)).collect();
        diff.quotient_prefix(&rhs.prefix(t - m + 1).diff(), t - m)
    }

    // Solve f o J = J o S. At the first nonzero resonance the normal form
    // changes from a x to a times the time-one map of the normalized derivation.
    fn normal_form(&mut self, n: usize) -> (FormalPowerSeries<T, C>, NormalForm<T, C>) {
        let mut j = FormalPowerSeries::from_vec(vec![T::zero(), T::one()]);
        let a = &self.f[1];
        let g = loop {
            let m = j.length();
            if m == n {
                return (j, NormalForm::Rotation(None));
            }
            let t = Self::next_precision(n, m, 1);
            let mut rhs = j.clone();
            rhs.scale_variable(a);
            let mut error = Self::residual(self.f.compose(&j, t), rhs, m, t);
            let mut resonance = None;
            for (i, x) in error.iter_mut().enumerate() {
                if self.powers[i + m - 1] == T::one() && !x.is_zero() {
                    resonance = Some(i + m);
                    break;
                }
                *x *= &self.inverse_divisors[i + m - 1];
            }
            if let Some(r) = resonance {
                if t == n {
                    let mut tail = FormalPowerSeries::zeros(n - r);
                    for i in r..n {
                        if self.powers[i - 1] == T::one() {
                            tail[i - r] = error[i - m].clone();
                        }
                        error[i - m] *= &self.inverse_divisors[i - 1];
                    }
                    return (
                        j.translate(m, &error, n, None),
                        NormalForm::Rotation(Some((r, tail))),
                    );
                }
                j = j.translate(m, &error, r, None);
                break r - 1;
            }
            j = j.translate(m, &error, t, None);
        };
        let m = g + 1;
        let t = 2 * m;
        let mut rhs = j.clone();
        rhs.scale_variable(a);
        let mut diff = Self::residual(self.f.compose(&j, t), rhs, m, t);
        let mut resonant = FormalPowerSeries::<T, C>::zeros(m);
        for (i, x) in diff.iter_mut().enumerate() {
            if self.powers[g + i] == T::one() {
                resonant[i] = x.clone();
            }
            *x *= &self.inverse_divisors[g + i];
        }
        j = j.translate(m, &diff, t, None);
        let c = resonant[0].clone();
        let mut norm = resonant.inv(m) * &c;
        let inv = |i| T::memorized_inv(&self.factorial, i);
        let nu = c.clone() * T::from(m) * inv(2) + &norm[g];
        norm[g] = T::zero();
        for i in 1..g {
            norm[i] *= T::from(g) * inv(g - i);
        }
        let h = norm.pow((-inv(g)).into(), m) << 1;
        j = j.undo_substitution(&h, t, &Substitution::new(&h.data, t - 1));
        let derivation = NormalDerivation { g, c, nu };
        self.kernels.resize_with(self.period, Vec::new);
        while j.length() < n {
            let m = j.length();
            let t = Self::next_precision(n, m, g + 1);
            let mut rhs = j.clone().resized(t);
            rhs.scale_variable(a);
            let rhs = derivation.apply(&rhs, T::memorized_inv_fact(&self.factorial));
            let diff = Self::residual(self.f.compose(&j, t), rhs, m, t);
            let fix = self.correction(&derivation, diff, m, t);
            j = j.translate(m - g, &fix, t, None);
        }
        (j, NormalForm::Derivation(derivation))
    }

    fn correction(
        &mut self,
        derivation: &NormalDerivation<T>,
        mut diff: FormalPowerSeries<T, C>,
        m: usize,
        t: usize,
    ) -> FormalPowerSeries<T, C> {
        let NormalDerivation { g, c, nu } = derivation;
        let g = *g;
        let first = m - g - 1;
        for i in (g..t - m).rev() {
            diff[i] = diff[i].clone() + nu.clone() * &diff[i - g];
        }
        diff /= c.clone();
        let mut z = vec![T::zero(); t + g];
        let fi = T::memorized_inv_fact(&self.factorial);
        for r in 0..g.min(t - m) {
            let start = first + r;
            let b: Vec<_> = diff.data[r..].iter().step_by(g).cloned().collect();
            let len = b.len();
            let kernel = &mut self.kernels[start % self.period];
            if kernel.len() < len {
                // Invert (a^start exp(D)-1), removing D at a resonance.
                let multiplier = self.powers[start].clone();
                let f = if multiplier == T::one() {
                    FormalPowerSeries::<T, C>::from_vec(fi[1..=len].to_vec())
                } else {
                    let mut f =
                        FormalPowerSeries::<T, C>::from_vec(fi[..len].to_vec()) * multiplier;
                    f[0] -= T::one();
                    f
                };
                *kernel = f.inv(len).data;
            }
            let (values, _) = derivation.solve_residue::<C>(start, &b, kernel, &[]);
            for (x, y) in z[start..].iter_mut().step_by(g).zip(values) {
                *x = y;
            }
        }
        let mut fix = FormalPowerSeries::zeros(t - m + g);
        for r in 0..fix.length() {
            let i = first - g + r;
            let x = if self.powers[i] == T::one() {
                (z[i + g].clone() + nu.clone() * &z[i]) * T::memorized_inv(&self.factorial, i)
            } else {
                c.clone() * &z[i]
            };
            fix[r] = if r >= g {
                x - nu.clone() * &fix[r - g]
            } else {
                x
            };
        }
        fix
    }

    fn derivation_output(
        &self,
        mut j: FormalPowerSeries<T, C>,
        derivation: &NormalDerivation<T>,
        k: usize,
        weights: &[T],
    ) -> (FormalPowerSeries<T, C>, Vec<T>) {
        let n = j.length();
        let period = self.period;
        let g = derivation.g;
        let len = n.div_ceil(g);
        let a = &self.f[1];
        j.scale_variable(&a.clone().pow(k));
        let factorial = T::memorized_inv_fact(&self.factorial);
        let mut exp = FormalPowerSeries::<T, C>::from_vec(factorial[..len].to_vec());
        exp.scale_variable(&T::from(k));
        let mut moments = vec![vec![T::zero(); len]; period];
        for s in 0..g {
            let b: Vec<_> = j.data[s..].iter().step_by(g).cloned().collect();
            let w: Vec<_> = weights[s..].iter().step_by(g).cloned().collect();
            let (values, row) = derivation.solve_residue::<C>(s, &b, &exp.data, &w);
            for (x, y) in j.data[s..].iter_mut().step_by(g).zip(values) {
                *x = y;
            }
            for (x, y) in moments[s % period].iter_mut().zip(row) {
                *x += y;
            }
        }
        // First evaluate the rotation a^i, then the time k+i in each residue class.
        if period > 1 {
            for i in 0..len {
                let p: FormalPowerSeries<T, C> = moments.iter().map(|row| row[i].clone()).collect();
                let values = if period <= 32 {
                    self.powers[..period]
                        .iter()
                        .map(|x| p.eval(x.clone()))
                        .collect()
                } else {
                    p.multipoint_evaluation_geometric(T::one(), a.clone(), period)
                };
                for (row, y) in moments.iter_mut().zip(values) {
                    row[i] = y;
                }
            }
        }
        let mut col = vec![T::zero(); n];
        for (r, mut p) in moments.into_iter().enumerate() {
            for (x, y) in p.iter_mut().zip(factorial) {
                *x *= y;
            }
            let p = FormalPowerSeries::<T, C>::from_vec(p);
            let points = p.multipoint_evaluation_arithmetic(
                T::from(k) + T::from(r),
                T::from(period),
                (n - r).div_ceil(period),
            );
            for (x, y) in col[r..].iter_mut().step_by(period).zip(points) {
                *x = y;
            }
        }
        (j, col)
    }

    fn rotation_output(
        &self,
        mut j: FormalPowerSeries<T, C>,
        tail: Option<(usize, FormalPowerSeries<T, C>)>,
        k: usize,
        weights: &[T],
    ) -> (FormalPowerSeries<T, C>, Vec<T>) {
        let n = j.length();
        let a = &self.f[1];
        let period = self.period;
        let mut h = FormalPowerSeries::zeros(n);
        let mut col = vec![T::zero(); n];
        let mut choose = vec![T::one(); n];
        j.scale_variable(&a.clone().pow(k));
        // The substitution difference raises the valuation by at least r-1.
        let terms = tail.as_ref().map_or(0, |(r, _)| (n - 2) / (r - 1));
        for b in 0..=terms {
            if b > 0 {
                let (r, s) = tail.as_ref().unwrap();
                let next = j.translate(*r, s, n, None);
                for (x, y) in j.iter_mut().zip(next) {
                    *x = y - &*x;
                }
                let inv = T::memorized_inv(&self.factorial, b);
                for (i, x) in choose.iter_mut().enumerate() {
                    *x *= (T::from(k) + T::from(i + 1) - T::from(b)) * &inv;
                }
            }
            let mut p = FormalPowerSeries::<T, C>::zeros(period);
            for i in 1..n {
                h[i] += choose[0].clone() * &j[i];
                p[i % period] += weights[i].clone() * &j[i];
            }
            let values = p.multipoint_evaluation_geometric(T::one(), a.clone(), period);
            for i in 0..n {
                col[i] += choose[i].clone() * &values[i % period];
            }
        }
        (h, col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        math::{Convolve, number_theoretic_transform::Montgomery32NttModulus},
        num::{
            Rational,
            mint_basic::{DynMIntU32, DynModuloU32, Modulo1000000009},
            montgomery::{MInt998244353 as M, Modulo998244353, MontgomeryReduction32},
        },
        rand,
        tools::{
            Xorshift,
            testutil::{integer_cases, sample_usize, sequence_cases},
        },
    };

    struct Modulo<const P: u32>;
    impl<const P: u32> MontgomeryReduction32 for Modulo<P> {
        const MOD: u32 = P;
    }
    impl<const P: u32> Montgomery32NttModulus for Modulo<P> {}
    type Modulo97 = Modulo<97>;
    type Small = FormalPowerSeries<MInt<Modulo97>, Convolve<Modulo97>>;

    fn sparse_inputs<T, C>(direct: usize) -> impl Iterator<Item = (usize, FormalPowerSeries<T, C>)>
    where
        T: FormalPowerSeriesCoefficient,
    {
        let mut rng = Xorshift::default();
        let mut cases = Vec::new();
        let degrees = sample_usize(&mut rng, 16, 1..=4130, 16);
        for deg in degrees.into_iter().chain(4127..=4129) {
            let width = rng.random(1usize..=15).min(deg - 1);
            let indices = (1..=width)
                .filter(|&d| d == 1 || d == width || rng.random(0..2) == 0)
                .collect();
            cases.push((deg, indices));
        }
        for lag in 1..16 {
            let deg = rng.random(512..=2048);
            let far = rng.random(16..deg - 1);
            cases.push((deg, vec![lag, far, far + 1]));
            let mut near: Vec<_> = (1..=lag)
                .filter(|&d| d == 1 || d == lag || rng.random(0..2) == 0)
                .collect();
            cases.push((deg, near.clone()));
            let stride = rng.random(2usize..=8);
            let expanded = deg.max(512 * stride + 1);
            cases.push((expanded, near.iter().map(|d| d * stride).collect()));
            if lag > 1 {
                near.push(far);
                cases.push((deg, near));
            }
            let first = rng.random(16..64);
            cases.push((deg, vec![first, first + 1, far]));
        }
        for min_degree in (63..=65).chain(1023..=1025) {
            let deg = rng.random(512.max(3 * min_degree)..=1024.max(5 * min_degree));
            cases.push((
                deg,
                vec![min_degree, min_degree + 1, rng.random(2 * min_degree..deg)],
            ));
        }
        for count in 16..=18 {
            let deg = rng.random(1024..=2048);
            let mut indices: Vec<_> = (2..deg).collect();
            rng.shuffle(&mut indices);
            indices.truncate(count - 1);
            indices.push(1);
            cases.push((deg, indices));
        }
        for deg in 255..=257 {
            let mut indices: Vec<_> = (1..deg).collect();
            rng.shuffle(&mut indices);
            indices.truncate(rng.random(73..=128));
            cases.push((deg, indices));
        }
        let modulus = <T::Base as MIntConvert<usize>>::mod_into();
        if modulus < 1 << 30 {
            for deg in direct - 1..=direct + 1 {
                cases.push((deg, (1..deg).collect()));
            }
        }
        let mut endpoints = [1, modulus - 1].into_iter();
        cases.into_iter().map(move |(deg, indices)| {
            let mut f = FormalPowerSeries::zeros(indices.iter().max().copied().unwrap_or(0) + 1);
            f[0] = T::from(rng.random(1..modulus));
            for i in indices {
                f[i] = T::from(endpoints.next().unwrap_or_else(|| rng.random(1..modulus)));
            }
            (deg, f)
        })
    }

    #[test]
    fn test_diff_integral() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            let n = rng.random(1..=300);
            let f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            let expected_diff = Fps998244353::from_vec(
                (1..n)
                    .map(|i| f[i] * MInt998244353::from(i as u32))
                    .collect(),
            );
            let expected_integral = Fps998244353::from_vec(
                std::iter::once(MInt998244353::zero())
                    .chain(
                        f.iter()
                            .enumerate()
                            .map(|(i, &x)| x / MInt998244353::from(i as u32 + 1)),
                    )
                    .collect(),
            );
            assert_eq!(expected_diff, f.clone().diff());
            assert_eq!(expected_integral, f.integral());
        }
    }

    #[test]
    fn test_inv() {
        let mut rng = Xorshift::default();
        let degrees: Vec<_> = (0..=33)
            .chain((6..=9).flat_map(|k| (1 << k) - 1..=(1 << k) + 5))
            .chain((0..40).map(|_| rng.random(0usize..=600)))
            .collect();
        for deg in degrees {
            for n in [
                rng.random(1..=deg.max(1)),
                deg.max(1),
                rng.random(deg + 1..=deg + 100),
            ] {
                for stride in [1, rng.random(2..=8)] {
                    let mut f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
                    for (i, value) in f.data.iter_mut().enumerate() {
                        if i % stride != 0 {
                            *value = MInt998244353::zero();
                        }
                    }
                    f[0] = MInt998244353::from(rng.random(1u32..998244353));
                    let mut expected = Fps998244353::zeros(deg);
                    if deg > 0 {
                        expected[0] = f[0].inv();
                    }
                    for i in 1..deg {
                        let mut sum = MInt998244353::zero();
                        for j in 1..=i.min(n - 1) {
                            sum += f[j] * expected[i - j];
                        }
                        expected[i] = -sum / f[0];
                    }
                    assert_eq!(f.inv(deg), expected);
                }
            }
        }

        fn check_sparse<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: ConvolveSteps<T = Vec<T>>,
        {
            for (deg, f) in sparse_inputs::<T, C>(FormalPowerSeries::<T, C>::INV_DIRECT) {
                let g = f.inv(deg);
                assert_eq!(g.length(), deg);
                let mut product = vec![T::zero(); deg];
                for (d, a) in f.iter().enumerate().filter(|(_, a)| !a.is_zero()) {
                    for (value, b) in product[d..].iter_mut().zip(g.iter()) {
                        *value += *a * b;
                    }
                }
                assert_eq!(product[0], T::one());
                assert!(product[1..].iter().all(Zero::is_zero));
            }
        }
        check_sparse::<MInt998244353, Convolve998244353>();
        check_sparse::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();
        DynMIntU32::set_mod(2_147_483_647);
        check_sparse::<DynMIntU32, MIntConvolve<DynModuloU32>>();

        // (1 - x) / (1 - 2x) has inverse 1 - x - x^2 - ...
        for modulus in [61, 1_073_741_789] {
            DynMIntU32::set_mod(modulus);
            for n in [16, 64, 128] {
                let mut f = Fps::<DynModuloU32>::from_vec(vec![DynMIntU32::one(); n]);
                for j in 2..n {
                    f[j] = f[j - 1] + f[j - 1];
                }
                let g = f.inv(n);
                assert_eq!(g.length(), n);
                assert_eq!(g[0], DynMIntU32::one());
                assert!(g.data[1..].iter().all(|&x| x == -DynMIntU32::one()));
            }
        }
    }

    #[test]
    fn test_sqrt() {
        let mut rng = Xorshift::default();
        let degrees: Vec<_> = (0..=33)
            .chain((6..=9).flat_map(|k| (1 << k) - 1..=(1 << k) + 5))
            .chain((0..40).map(|_| rng.random(0usize..=600)))
            .collect();
        for deg in degrees {
            for n in [
                rng.random(1..=deg.max(1)),
                deg.max(1),
                rng.random(deg + 1..=deg + 100),
            ] {
                for stride in [1, rng.random(2..=8)] {
                    let mut f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
                    for (i, value) in f.data.iter_mut().enumerate() {
                        if i % stride != 0 {
                            *value = MInt998244353::zero();
                        }
                    }
                    for value in &mut f.data[1..] {
                        if rng.random(0..2) == 0 {
                            *value = MInt998244353::zero();
                        }
                    }
                    let root = MInt998244353::from(rng.random(1u32..998244353));
                    f[0] = root * root;
                    let mut expected = Fps998244353::zeros(deg);
                    if deg > 0 {
                        expected[0] = f[0].sqrt().unwrap();
                    }
                    for i in 1..deg {
                        let mut sum = MInt998244353::zero();
                        for j in 1..i {
                            sum += expected[j] * expected[i - j];
                        }
                        expected[i] = (f.coeff(i) - sum) / (expected[0] * MInt998244353::from(2));
                    }
                    assert_eq!(f.sqrt(deg), Some(expected));
                }
            }
        }
        for coefficient in (0..32u32).chain((0..100).map(|_| rng.random(0u32..998244353))) {
            for deg in [0, 1] {
                let coefficient = MInt998244353::from(coefficient);
                let f = Fps998244353::from_vec(vec![coefficient]);
                let expected = coefficient.sqrt().map(|root| vec![root; deg]);
                assert_eq!(f.sqrt(deg).map(|f| f.data), expected);
            }
        }

        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficientSqrt + From<isize> + std::fmt::Debug,
            C: ConvolveSteps<T = Vec<T>>,
        {
            let mut rng = Xorshift::default();
            for _ in 0..16 {
                // More than four terms after 128 must exercise the transform-based update.
                let deg = rng.random(133..=256);
                let mut expected: Vec<_> = (0..deg)
                    .map(|_| T::from(rng.random(-2502isize..0)))
                    .collect();
                expected[0] = T::one();
                let mut f = FormalPowerSeries::<T, C>::zeros(deg);
                for i in 0..deg {
                    for j in 0..deg - i {
                        f[i + j] += expected[i].clone() * &expected[j];
                    }
                }
                assert_eq!(f.sqrt(deg).unwrap().data, expected);
            }
        }

        struct Mod<const P: u32>;
        impl<const P: u32> MontgomeryReduction32 for Mod<P> {
            const MOD: u32 = P;
        }
        impl<const P: u32> Montgomery32NttModulus for Mod<P> {}

        struct LinearTruncated;
        impl ConvolveSteps for LinearTruncated {
            type T = Vec<MInt998244353>;
            type F = Vec<MInt998244353>;
            fn length(t: &Self::T) -> usize {
                t.len()
            }
            fn transform(mut t: Self::T, len: usize) -> Self::F {
                t.resize(len, MInt998244353::zero());
                t
            }
            fn inverse_transform(mut f: Self::F, len: usize) -> Self::T {
                f.resize(len, MInt998244353::zero());
                f
            }
            fn multiply(f: &mut Self::F, g: &Self::F) {
                let mut result = vec![MInt998244353::zero(); f.len()];
                for (i, x) in f.iter().enumerate() {
                    for (j, y) in g.iter().enumerate().take(result.len() - i) {
                        result[i + j] += *x * *y;
                    }
                }
                *f = result;
            }
        }

        check::<MInt998244353, Convolve998244353>();
        DynMIntU32::set_mod(2503);
        check::<DynMIntU32, Convolve<(DynModuloU32, (Mod<257>, Mod<769>, Mod<3329>))>>();
        check::<MInt998244353, LinearTruncated>();

        fn check_sparse<T, C>()
        where
            T: FormalPowerSeriesCoefficientSqrt + Copy + Debug,
            C: ConvolveSteps<T = Vec<T>>,
        {
            for (deg, mut f) in sparse_inputs::<T, C>(FormalPowerSeries::<T, C>::SQRT_DIRECT) {
                f[0] = f[0] * f[0];
                let g = f.sqrt(deg).unwrap();
                assert_eq!(g.length(), deg);
                if deg <= 64 {
                    for i in 0..deg {
                        let value: T = (0..=i).fold(T::zero(), |sum, j| sum + g[j] * g[i - j]);
                        assert_eq!(value, f.coeff(i));
                    }
                } else {
                    assert_eq!((&g * &g).prefix(deg), f.resized(deg));
                }
            }
        }
        check_sparse::<MInt998244353, Convolve998244353>();
        check_sparse::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();
    }

    #[test]
    fn test_log() {
        let mut rng = Xorshift::default();
        let degrees: Vec<_> = (0..=33)
            .chain((6..=9).flat_map(|k| (1 << k) - 1..=(1 << k) + 5))
            .chain((0..40).map(|_| rng.random(0usize..=600)))
            .collect();
        for deg in degrees {
            for n in [
                rng.random(1..=deg.max(1)),
                deg.max(1),
                rng.random(deg + 1..=deg + 100),
            ] {
                for step in [1, rng.random(1..=n)] {
                    for stride in [1, rng.random(2..=8)] {
                        let mut f = Fps998244353::zeros(n);
                        for value in f.data.iter_mut().step_by(stride) {
                            if rng.random(0..step) == 0 {
                                *value = rng.random(..);
                            }
                        }
                        f[0] = MInt998244353::from(rng.random(1u32..998244353));
                        let mut expected = Fps998244353::zeros(deg);
                        for i in 1..deg {
                            let mut value = f.coeff(i) * MInt998244353::from(i);
                            for j in 1..i.min(n) {
                                value -= f[j] * MInt998244353::from(i - j) * expected[i - j];
                            }
                            expected[i] = value / (f[0] * MInt998244353::from(i));
                        }
                        assert_eq!(f.log(deg), expected, "{n}/{deg}/{step}");
                    }
                }
            }
        }

        fn check_sparse<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: ConvolveSteps<T = Vec<T>>,
        {
            for (deg, f) in sparse_inputs::<T, C>(FormalPowerSeries::<T, C>::LOG_DIRECT) {
                let g = f.log(deg);
                assert!(g[0].is_zero());
                let mut product = vec![T::zero(); deg];
                for (d, a) in f.iter().enumerate().filter(|(_, a)| !a.is_zero()) {
                    for (j, value) in product[d..].iter_mut().enumerate() {
                        *value += *a * T::from(j) * g[j];
                    }
                }
                for (i, value) in product.into_iter().enumerate() {
                    assert_eq!(value, T::from(i) * f.coeff(i));
                }
            }
        }
        check_sparse::<MInt998244353, Convolve998244353>();
        check_sparse::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();
    }

    #[test]
    fn test_exp() {
        let mut rng = Xorshift::default();
        for case in 0..60 {
            let deg = rng.random(0usize..=600);
            let n = rng.random(deg.max(1)..=deg + 100);
            let mut f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            let stride = if case % 2 == 0 { 1 } else { rng.random(2..=8) };
            for (i, value) in f.data.iter_mut().enumerate() {
                if i % stride != 0 {
                    *value = MInt998244353::zero();
                }
            }
            assert_eq!(Fps998244353::zero(), f.inv(0));
            f[0] = MInt998244353::zero();
            assert_eq!(Fps998244353::zero(), f.exp(0));
            assert_eq!(
                Fps998244353::zero().exp(deg),
                Fps998244353::one().resized(deg)
            );
            let mut expected = Fps998244353::zeros(deg);
            if deg > 0 {
                expected[0] = MInt998244353::one();
            }
            for i in 1..deg {
                let mut value = MInt998244353::zero();
                for j in 1..=i {
                    value += f[j] * MInt998244353::from(j as u32) * expected[i - j];
                }
                expected[i] = value / MInt998244353::from(i as u32);
            }
            assert_eq!(expected, f.exp(deg));
        }

        fn check_sparse<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: NttReuse<T = Vec<T>>,
            C::F: Clone,
        {
            let x = FormalPowerSeries::from_vec(vec![T::zero(), T::one()]);
            for (deg, mut f) in sparse_inputs::<T, C>(FormalPowerSeries::<T, C>::EXP_DIRECT)
                .chain([((1 << 17) + 3, x)])
            {
                f[0] = T::zero();
                let g = f.exp(deg);
                assert_eq!(g[0], T::one());
                let mut product = vec![T::zero(); deg];
                for (d, a) in f.iter().enumerate().filter(|(_, a)| !a.is_zero()) {
                    let derivative = T::from(d) * a;
                    for (value, b) in product[d..].iter_mut().zip(g.iter()) {
                        *value += derivative * b;
                    }
                }
                for (i, value) in product.into_iter().enumerate() {
                    assert_eq!(T::from(i) * g[i], value);
                }
            }
        }
        check_sparse::<MInt998244353, Convolve998244353>();
        check_sparse::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();
        DynMIntU32::set_mod(2_147_483_647);
        check_sparse::<DynMIntU32, MIntConvolve<DynModuloU32>>();
    }

    #[test]
    fn test_pow() {
        let mut rng = Xorshift::default();
        let sizes: Vec<_> = (0..=16)
            .flat_map(|n| (0..=16).map(move |deg| (n, deg)))
            .chain((0..80).map(|_| (rng.random(17..=300), rng.random(17..=300))))
            .collect();
        for (n, deg) in sizes {
            for step in [1, rng.random(1..=n.max(1))] {
                for stride in [1, rng.random(2..=8)] {
                    for shift in [0, rng.random(0..=n)] {
                        let mut f = Fps998244353::zeros(n);
                        for value in f.data[shift..].iter_mut().step_by(stride) {
                            if rng.random(0..step) == 0 {
                                *value = rng.random(..);
                            }
                        }
                        let mut expected = vec![MInt998244353::zero(); deg];
                        if deg > 0 {
                            expected[0] = MInt998244353::one();
                        }
                        for rhs in 0..=7 {
                            assert_eq!(
                                f.pow(rhs, deg).data,
                                expected,
                                "{n}/{deg}/{step}/{shift}/{rhs}"
                            );
                            let mut next = vec![MInt998244353::zero(); deg];
                            for i in 0..deg {
                                for j in 0..n.min(deg - i) {
                                    next[i + j] += expected[i] * f[j];
                                }
                            }
                            expected = next;
                        }
                    }
                }
            }
        }
        let powers: Vec<_> = [0, 1, 998244352, 998244353, 998244354, usize::MAX]
            .into_iter()
            .chain((0..30).map(|_| rng.random(..)))
            .collect();
        for rhs in powers {
            let deg = rng.random(33..=600);
            let c = MInt998244353::from(rng.random(1u32..998244353));
            for geometric in [false, true] {
                let mut f = vec![MInt998244353::one(); if geometric { deg } else { 2 }];
                for i in 1..f.len() {
                    f[i] = f[i - 1] * c;
                }
                let mut expected = vec![MInt998244353::one(); deg];
                // Coefficients of (1 + cx)^rhs and (1 - cx)^(-rhs).
                for i in 1..deg {
                    let factor = if geometric {
                        MInt998244353::from(rhs) + MInt998244353::from(i - 1)
                    } else {
                        MInt998244353::from(rhs) - MInt998244353::from(i - 1)
                    };
                    expected[i] = expected[i - 1] * c * factor / MInt998244353::from(i);
                }
                assert_eq!(Fps998244353::from_vec(f).pow(rhs, deg).data, expected);
            }
        }

        fn check_sparse<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: NttReuse<T = Vec<T>>,
            C::F: Clone,
        {
            for (deg, f) in sparse_inputs::<T, C>(FormalPowerSeries::<T, C>::POW_DIRECT) {
                let mut expected = vec![T::one()];
                for _ in 0..5 {
                    let mut next = vec![T::zero(); deg];
                    for (d, a) in f.iter().enumerate().filter(|(_, a)| !a.is_zero()) {
                        for (value, b) in next[d..].iter_mut().zip(&expected) {
                            *value += *a * b;
                        }
                    }
                    expected = next;
                }
                assert_eq!(f.pow(5, deg).data, expected);
            }
        }
        check_sparse::<MInt998244353, Convolve998244353>();
        check_sparse::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();

        // Choose the square so both products in the recurrence approach p².
        for p in [61, 1_073_741_789usize] {
            DynMIntU32::set_mod(p as u32);
            for n in [16, 64, 128] {
                let mut f = Fps::<DynModuloU32>::from_vec(vec![-DynMIntU32::one(); n]);
                f[0] = DynMIntU32::one();
                let mut square = f.clone();
                for i in 1..n {
                    let cross: DynMIntU32 = (1..i).map(|j| f[j] * f[i - j]).sum();
                    if i < 8 {
                        square[i] = cross + f[i] + f[i];
                    } else {
                        square[i] = DynMIntU32::from(p - p / i + 1);
                        f[i] = (square[i] - cross) / DynMIntU32::from(2);
                    }
                }
                assert_eq!(f.pow(2, n), square);
            }
        }
    }

    #[test]
    fn test_bostan_mori() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 0..200, m: 1..200, t: 0usize..=1, k: 0..[10, 1_000][t]);
            let f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            let g = Fps998244353::from_vec(rng.random_iter(..).take(m).collect());
            let expected = f.clone().bostan_mori(g.clone(), k);
            let result = (f * g.inv(k + 1)).data.get(k).cloned().unwrap_or_default();
            assert_eq!(result, expected);

            let f = Fps::<Modulo1000000009>::from_vec(rng.random_iter(..).take(n).collect());
            let g = Fps::<Modulo1000000009>::from_vec(rng.random_iter(..).take(m).collect());
            let expected = f.clone().bostan_mori(g.clone(), k);
            let result = (f * g.inv(k + 1)).data.get(k).cloned().unwrap_or_default();
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn test_bostan_mori_msb() {
        fn check<C>()
        where
            C: NttReuse<T = Vec<M>>,
        {
            let mut rng = Xorshift::default();
            for d in sample_usize(&mut rng, 33, 1..=140, 20) {
                for k in [0, 1, 2, d, rng.random(..=1_000_000_000)] {
                    let f: FormalPowerSeries<M, C> = rng.random_iter(..).take(d).collect();
                    let g: FormalPowerSeries<M, C> = rng.random_iter(..).take(d + 1).collect();
                    let expected = f.clone().bostan_mori(g.clone(), k);
                    let g = g.bostan_mori_msb(k);
                    assert_eq!(g.length(), d);
                    assert_eq!((f * g)[d - 1], expected);
                }
            }
        }
        check::<Convolve998244353>();
        check::<MIntConvolve<Modulo998244353>>();
    }

    #[test]
    fn test_pow_mod() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, s: 0usize..=1, n: 2..[20, 140][s], t: 0usize..=1, k: 0..[10, 1_000_000_000][t]);
            let f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            let mut expected = Fps998244353::one();
            {
                let mut p = Fps998244353::one() << 1;
                let mut k = k;
                while k > 0 {
                    if k & 1 == 1 {
                        expected = (expected * &p) % &f;
                    }
                    p = (&p * &p) % &f;
                    k >>= 1;
                }
            }

            let result = f.pow_mod(k);
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn test_multipoint_evaluation() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..100, m: 0..100);
            let f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            let points: Vec<_> = rng.random_iter(..).take(m).collect();
            let expected = points.iter().map(|&x| f.eval(x)).collect::<Vec<_>>();
            assert_eq!(expected, f.multipoint_evaluation(&points));

            let f = Fps::<Modulo1000000009>::from_vec(rng.random_iter(..).take(n).collect());
            let points: Vec<_> = rng.random_iter(..).take(m).collect();
            let expected = points.iter().map(|&x| f.eval(x)).collect::<Vec<_>>();
            assert_eq!(expected, f.multipoint_evaluation(&points));
        }

        for (n, m) in [(65, 512), (65, 513), (1025, 1024), (257, 1025)] {
            let f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            let mut points: Vec<_> = rng.random_iter(..).take(m).collect();
            points[0] = MInt998244353::zero();
            points[m - 1] = points[1];
            let expected: Vec<_> = points.iter().map(|&x| f.eval(x)).collect();
            assert_eq!(f.multipoint_evaluation(&points), expected);
        }

        fn check<P: Montgomery32NttModulus>(rng: &mut Xorshift, n: usize, m: usize) {
            let mut values = rng.random_iter(0..P::MOD).map(MInt::<P>::from);
            let f: FormalPowerSeries<_, Convolve<P>> = values.by_ref().take(n).collect();
            let points: Vec<_> = values.take(m).collect();
            let expected: Vec<_> = points.iter().map(|&x| f.eval(x)).collect();
            assert_eq!(f.multipoint_evaluation(&points), expected);
        }
        check::<Modulo97>(&mut rng, 40, 40);
        check::<Modulo<193>>(&mut rng, 40, 96);
        check::<Modulo<193>>(&mut rng, 513, 193);
    }

    #[test]
    fn test_sum_of_powers() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 0..100, m: 0..10);
            let a: Vec<_> = rng.random_iter(..).take(n).collect();
            let result = Fps998244353::sum_of_powers(a.iter().cloned(), m + 1);
            for k in 0..=m {
                let mut expected = MInt998244353::zero();
                for &x in &a {
                    expected += x.pow(k);
                }
                assert_eq!(result[k], expected);
            }
        }
    }

    #[test]
    fn test_power_projection() {
        macro_rules! check {
            ($mint:ty, $fps:ty, $rng:expr, $n:expr, $m:expr) => {{
                let f: Vec<$mint> = $rng.random_iter(..).take($n).collect();
                let w: Vec<$mint> = $rng.random_iter(..).take($n).collect();
                let mut power = vec![<$mint>::zero(); $n];
                power[0] = <$mint>::one();
                let mut expected = Vec::with_capacity($m);
                for _ in 0..$m {
                    expected.push(
                        w.iter()
                            .zip(&power)
                            .map(|(&w, &coefficient)| w * coefficient)
                            .sum(),
                    );
                    let mut next = vec![<$mint>::zero(); $n];
                    for (i, &left) in power.iter().enumerate() {
                        for (j, &right) in f[..$n - i].iter().enumerate() {
                            next[i + j] += left * right;
                        }
                    }
                    power = next;
                }
                assert_eq!(
                    <$fps>::from_vec(expected),
                    <$fps>::from_vec(f).power_projection(&w, $m)
                );
            }};
        }

        let mut rng = Xorshift::default();
        assert_eq!(
            Fps998244353::one().power_projection(&[], 4),
            Fps998244353::zeros(4)
        );
        let x = Fps998244353::from_vec(vec![M::zero(), M::one()]);
        // The sum of [x^j](x/(1-x))^i over j < n is binom(n-1,i).
        let check_binomial = |n| {
            let mut f = Fps998244353::from_vec(vec![M::one(); n]);
            f[0] = M::zero();
            let mut binomial = M::one();
            for (i, &value) in f.power_projection(&vec![M::one(); n], n).iter().enumerate() {
                assert_eq!(value, binomial);
                binomial *= M::from(n - 1 - i);
                binomial /= M::from(i + 1);
            }
        };
        check_binomial(8193);
        // A sign error in the last coefficient cancels over an even number of middle layers.
        #[cfg(target_arch = "x86_64")]
        check_binomial(16385);
        check!(MInt998244353, Fps998244353, rng, 512, 9);
        check!(MInt998244353, Fps998244353, rng, 2048, 3);
        let mut weights: Vec<M> = rng.random_iter(..).take(513).collect();
        assert_eq!(x.power_projection(&weights, 0), Fps998244353::zero());
        let projection = x.power_projection(&weights, 514);
        weights.push(M::zero());
        assert_eq!(projection.data, weights);
        for modulus in [2, 3, 8, 17] {
            DynMIntU32::set_mod(modulus);
            check!(DynMIntU32, Fps<DynModuloU32>, rng, 17, 33);
        }
        for _ in 0..100 {
            let n = rng.random(1usize..=40);
            let m = rng.random(0usize..=50);
            check!(MInt998244353, Fps998244353, rng, n, m);
            check!(MInt<Modulo1000000009>, Fps<Modulo1000000009>, rng, n, m);
        }
    }

    #[test]
    fn test_mul_of_pow_sparse() {
        let mut rng = Xorshift::default();
        for _ in 0..200 {
            let n = rng.random(0usize..100);
            let prob = rng.random(0u32..100) as f64 / 100.0;
            let exp_p = rng.random(-5isize..5);
            let exp_q = rng.random(-5isize..5);
            let mut p = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            let mut q = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            for i in 0..n {
                if exp_p >= 0 && rng.gen_bool(prob) {
                    p[i] = MInt998244353::zero();
                }
                if exp_q >= 0 && rng.gen_bool(prob) {
                    q[i] = MInt998244353::zero();
                }
            }
            let mut expected = Fps998244353::one();
            if exp_p >= 0 {
                expected *= p.pow(exp_p as usize, n);
            } else {
                expected *= p.inv(n).pow((-exp_p) as usize, n);
            }
            if exp_q >= 0 {
                expected *= q.pow(exp_q as usize, n);
            } else {
                expected *= q.inv(n).pow((-exp_q) as usize, n);
            }
            expected.truncate(n);
            let result = p.mul_of_pow_sparse(&q, exp_p, exp_q, n);
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn test_exp_of_div_sparse() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            let n = rng.random(1usize..100);
            let prob = rng.random(0u32..100) as f64 / 100.0;
            let mut p = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            let mut q = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            for i in 0..n - 1 {
                if rng.gen_bool(prob) {
                    p[i] = MInt998244353::zero();
                    q[i] = MInt998244353::zero();
                }
                if rng.gen_bool(prob) {
                    p[i] = MInt998244353::zero();
                }
            }
            let k = q.iter().position(|x| !x.is_zero()).unwrap();
            p[k] = MInt998244353::zero();
            let expected = ((&p >> k) * (&q >> k).inv(n)).prefix(n).exp(n);
            let result = p.exp_of_div_sparse(&q, n);
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn test_compositional_inverse() {
        fn check<T, C>(f: FormalPowerSeries<T, C>, deg: usize)
        where
            T: FormalPowerSeriesCoefficient,
            C: NttReuse<T = Vec<T>>,
            C::F: Clone,
        {
            let g = f.compositional_inverse(deg);
            assert_eq!(g.length(), deg);
            let mut composition = vec![T::zero(); deg];
            for coefficient in f.iter().take(deg).rev() {
                for i in (1..deg).rev() {
                    composition[i] =
                        (1..=i).fold(T::zero(), |sum, j| sum + g[j].clone() * &composition[i - j]);
                }
                composition[0] = coefficient.clone();
            }
            for (i, x) in composition.into_iter().enumerate() {
                let coefficient: usize = x.into();
                assert_eq!(
                    coefficient,
                    usize::from(i == 1),
                    "precision {deg}, index {i}"
                );
            }
        }

        let mut rng = Xorshift::default();
        check(Fps998244353::zero(), 0);
        check(Fps998244353::zero(), 1);
        for deg in (0..=34).chain(63..=66).chain(127..=130) {
            for len in [2, 3, deg.max(2) + 3] {
                let mut f: Vec<usize> = rng.random_iter(0..998244353).take(len).collect();
                f[0] = 0;
                f[1] = if deg % 2 == 0 { 1 } else { 17 };
                check(
                    Fps998244353::from_vec(f.iter().copied().map(Into::into).collect()),
                    deg,
                );
                check(
                    Fps::<Modulo1000000009>::from_vec(f.into_iter().map(Into::into).collect()),
                    deg,
                );
            }
        }
        for deg in (511..=514).chain(1023..=1026) {
            check(
                Fps998244353::from_vec([0usize, 7, 11].map(Into::into).into()),
                deg,
            );
        }
        for (deg, len) in [(131, 9), (259, 18), (515, 33)] {
            let mut f = vec![MInt998244353::one(); len];
            f[0] = MInt998244353::zero();
            f[1] = MInt998244353::from(17);
            check(Fps998244353::from_vec(f), deg);
        }
        for deg in (255..=258).chain(1023..=1026).chain(8191..=8194) {
            for (a, b) in [(1isize, -1isize), (-1, 7), (17, -3)] {
                let a = MInt998244353::from(a);
                let b = MInt998244353::from(b);
                let geometric =
                    |first, ratio| std::iter::successors(Some(first), move |x| Some(*x * ratio));
                let f = once(MInt998244353::zero()).chain(geometric(a, b));
                let f = Fps998244353::from_vec(f.take(deg).collect());
                // The inverse of ax/(1-bx) is x/(a+bx).
                let expected = once(MInt998244353::zero()).chain(geometric(a.inv(), -b / a));
                assert!(
                    f.compositional_inverse(deg)
                        .into_iter()
                        .eq(expected.take(deg))
                );
            }
        }
    }

    #[test]
    fn test_stirling_numbers() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: NttReuse<T = Vec<T>>,
            C::F: Clone,
        {
            let mut first = vec![vec![T::one()]];
            let mut second = first.clone();
            for n in 0..=130 {
                if n > 0 {
                    let mut a = vec![T::zero(); n + 1];
                    let mut b = a.clone();
                    for k in 1..=n {
                        a[k] = first[n - 1][k - 1];
                        b[k] = second[n - 1][k - 1];
                        if k < n {
                            a[k] -= T::from(n - 1) * first[n - 1][k];
                            b[k] += T::from(k) * second[n - 1][k];
                        }
                    }
                    first.push(a);
                    second.push(b);
                }
                assert_eq!(FormalPowerSeries::<T, C>::stirling_first(n).data, first[n]);
                assert_eq!(
                    FormalPowerSeries::<T, C>::stirling_second(n).data,
                    second[n]
                );
                if n <= 16 || [32, 65, 130].contains(&n) {
                    for k in 0..=n {
                        let a = FormalPowerSeries::<T, C>::stirling_first_fixed_k(n, k);
                        let b = FormalPowerSeries::<T, C>::stirling_second_fixed_k(n, k);
                        assert!(a.into_iter().eq(first[k..].iter().map(|row| row[k])));
                        assert!(b.into_iter().eq(second[k..].iter().map(|row| row[k])));
                    }
                }
            }
        }
        check::<MInt998244353, Convolve998244353>();
        check::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();

        // The longest transform modulo 7681 has length 512.
        for (n, k) in [(512, 2), (768, 384), (1024, 512), (1030, 513)] {
            let mut column = vec![MInt::zero(); n - k + 1];
            column[0] = MInt::one();
            for i in 1..=k {
                let factor = MInt::from(i);
                for j in 1..column.len() {
                    let term = column[j - 1] * factor;
                    column[j] += term;
                }
            }
            let actual: FormalPowerSeries<MInt<Modulo<7681>>, Convolve<Modulo<7681>>> =
                FormalPowerSeries::stirling_second_fixed_k(n, k);
            assert_eq!(actual.data, column, "{n} {k}");
        }
    }

    #[test]
    fn test_bell_numbers() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: NttReuse<T = Vec<T>>,
            C::F: Clone,
        {
            let mut row = vec![T::one()];
            let mut bell = vec![T::one()];
            for n in 0..=258 {
                assert_eq!(FormalPowerSeries::<T, C>::bell_numbers(n).data, bell);
                row.insert(0, row[n]);
                for i in 1..=n + 1 {
                    row[i] = row[i] + row[i - 1];
                }
                bell.push(row[0]);
            }
        }
        check::<MInt998244353, Convolve998244353>();
        check::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();
    }

    #[test]
    fn test_bernoulli_numbers() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: ConvolveSteps<T = Vec<T>>,
        {
            let mut binom = vec![T::one()];
            let mut bernoulli = vec![T::one()];
            for n in 0..=258 {
                binom.push(T::one());
                for i in (1..=n).rev() {
                    binom[i] = binom[i] + binom[i - 1];
                }
                if n != 0 {
                    let mut sum = T::zero();
                    for i in 0..n {
                        sum += binom[i] * bernoulli[i];
                    }
                    bernoulli.push(-sum / binom[n]);
                }
                assert_eq!(
                    FormalPowerSeries::<T, C>::bernoulli_numbers(n).data,
                    bernoulli
                );
            }
        }
        check::<MInt998244353, Convolve998244353>();
        check::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();
    }

    #[test]
    fn test_partition_numbers() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: ConvolveSteps<T = Vec<T>>,
        {
            let mut p = [T::zero(); 1026];
            p[0] = T::one();
            for n in 0..p.len() {
                if n > 0 {
                    for i in n..p.len() {
                        p[i] += p[i - n];
                    }
                }
                if n <= 258 || n.is_power_of_two() || (n - 1).is_power_of_two() {
                    assert_eq!(
                        FormalPowerSeries::<T, C>::partition_numbers(n).data,
                        p[..=n]
                    );
                }
            }
        }
        check::<MInt998244353, Convolve998244353>();
        check::<MInt<Modulo1000000009>, MIntConvolve<Modulo1000000009>>();
    }

    #[test]
    fn test_count_multiset_sum() {
        let mut rng = Xorshift::default();
        for n in sample_usize(&mut rng, 32, 0..=1025, 96) {
            let mut counts = Fps998244353::zeros(n);
            let mut expected = Fps998244353::one().resized(n + 1);
            for i in 1..n {
                let count = rng.random(0..=3usize);
                counts[i] = MInt998244353::from(count);
                for _ in 0..count {
                    for j in i..=n {
                        let x = expected[j - i];
                        expected[j] += x;
                    }
                }
            }
            for d in [0, n / 2, n, n + 1] {
                let result = counts.count_multiset_sum(d);
                assert_eq!(result, expected.prefix_ref(d));
            }
        }
    }

    #[test]
    fn test_linear_sum_of_exp() {
        let mut rng = Xorshift::default();
        let fact = MemorizedFactorial::new(257);
        for n in sample_usize(&mut rng, 32, 0..=257, 48)
            .into_iter()
            .chain([511, 512, 513, 1025])
        {
            let mut terms: Vec<(M, M)> = rng.random_iter((.., ..)).take(n).collect();
            for (i, (w, x)) in terms.iter_mut().enumerate() {
                if n > 257 || i % 5 == 0 {
                    *x = M::from(i % 7);
                }
                if n <= 32 && (i == 0 || i + 1 == n) {
                    *w = M::zero();
                }
            }
            for d in [0, 1, 64, 65, 129, 160, 161, 257] {
                let result = Fps998244353::linear_sum_of_exp(terms.iter().copied(), d);
                assert_eq!(result.length(), d);
                let mut expected = Fps998244353::zeros(d);
                for &(mut a, b) in &terms {
                    for x in expected.iter_mut() {
                        *x += a;
                        a *= b;
                    }
                }
                for i in 0..d {
                    assert_eq!(result.coeff(i) * fact.fact[i], expected[i]);
                }
            }
        }
    }

    #[test]
    fn test_product_all() {
        let mut rng = Xorshift::default();
        for (count, degree) in [
            (0, 0),
            (1, 0),
            (7, 1),
            (8, 8),
            (9, 9),
            (16, 16),
            (32, 17),
            (64, 8),
            (64, 17),
            (128, 9),
            (16, 127),
            (16, 128),
            (16, 129),
        ] {
            let mut inputs: Vec<Fps998244353> = (0..count)
                .map(|_| rng.random_iter(..).take(degree + 1).collect())
                .collect();
            for limit in [63, 64, 65, 128, 129, 257] {
                let mut expected = vec![MInt998244353::one()];
                for f in &inputs {
                    let mut product =
                        vec![MInt998244353::zero(); (expected.len() + degree).min(limit)];
                    for (i, a) in expected.into_iter().enumerate() {
                        for (z, b) in product[i..].iter_mut().zip(f) {
                            *z += a * b;
                        }
                    }
                    expected = product;
                }
                let result = Fps998244353::product_all(inputs.iter().cloned(), limit);
                assert_eq!(result.data, expected);
            }
            inputs.push(Fps998244353::zero());
            assert_eq!(
                Fps998244353::product_all(inputs, 64),
                Fps998244353::zeros((count * degree).min(64))
            );
        }
        let f: Fps998244353 = rng.random_iter(..).take(130).collect();
        let expected = f.prefix_ref(64);
        assert_eq!(
            Fps998244353::product_all([f, Fps998244353::one()], 64),
            expected
        );

        let mut expected = Small::one();
        let factors = (0..64).map(|_| {
            let f: Small = rng.random_iter(..).take(18).collect();
            expected = (&expected * &f).prefix(65);
            f
        });
        let product = Small::product_all(factors, 65);
        assert_eq!(product, expected);
    }

    #[test]
    fn test_div_rem() {
        let mut rng = Xorshift::default();
        for size in [128, 256, 512, 1024, 2048] {
            let limit = size + size / 4;
            for n in [size / 2, size + 1, limit, limit + 1] {
                let mut q: Fps998244353 = rng.random_iter(..).take(n).collect();
                q[n - 1] = MInt998244353::one();
                let boundary = size + size / 2 + size / 16;
                for degree in [size, size + 1, limit, limit + 1, boundary] {
                    let mut g: Fps998244353 = rng.random_iter(..).take(degree + 1).collect();
                    g[degree] = MInt998244353::one();
                    let product = &q * &g;
                    for len in [0, degree] {
                        let mut r: Fps998244353 = rng.random_iter(..).take(len).collect();
                        r.trim_tail_zeros();
                        let (div, rem) = (&product + &r).div_rem(g.clone());
                        assert_eq!(div, q);
                        assert_eq!(rem, r);
                    }
                }
            }
        }

        type Small = FormalPowerSeries<MInt<Modulo<257>>, Convolve<Modulo<257>>>;
        let mut q: Small = rng.random_iter(..).take(65).collect();
        q[64] = MInt::one();
        for degree in [256, 257, 512, 513, 4096, 4097] {
            let mut g: Small = rng.random_iter(..).take(degree + 1).collect();
            g[degree] = MInt::one();
            let (div, rem) = (&q * &g).div_rem(g);
            assert_eq!(div, q);
            assert_eq!(rem, Small::zero());
        }

        type Short = FormalPowerSeries<MInt<Modulo<193>>, Convolve<Modulo<193>>>;
        for n in [149, 513] {
            for degree in [1, 64, 65] {
                let mut q: Short = rng.random_iter(..).take(n).collect();
                q[n - 1] = MInt::one();
                let mut g: Short = rng.random_iter(..).take(degree + 1).collect();
                g[degree] = MInt::one();
                let r: Short = rng.random_iter(..).take(degree).collect();
                assert_eq!((&q * &g + &r).div_rem(g), (q, r.trimmed()));
            }
        }
    }

    #[test]
    fn test_quotient_prefix() {
        let mut rng = Xorshift::default();
        // This length is solved in three overlapping windows.
        let n = 170_000;
        let f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
        let mut g = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
        g[0] = MInt998244353::one();
        let q = f.clone().quotient_prefix(&g, n);
        for i in [0, 65_535, 65_536, 131_071, 131_072, n - 1] {
            let value: MInt998244353 = (0..=i).map(|j| q[j] * g[i - j]).sum();
            assert_eq!(value, f[i], "{i}");
        }
        fn check<P, C>(rng: &mut Xorshift, sizes: &[usize], degrees: &[usize])
        where
            P: MIntConvert<usize>,
            C: ConvolveSteps<T = Vec<MInt<P>>>,
        {
            for &n in sizes {
                for &d in degrees {
                    let mut values = rng.random_iter(0..P::mod_into()).map(MInt::<P>::from);
                    let f: FormalPowerSeries<_, C> = values.by_ref().take(n).collect();
                    let mut g: FormalPowerSeries<_, _> = values.take(d + 1).collect();
                    g[0] = MInt::from(7usize);
                    let q = f.clone().quotient_prefix(&g, n);
                    assert_eq!((q * g).prefix(n), f);
                }
            }
        }
        check::<Modulo97, Convolve<Modulo97>>(
            &mut rng,
            &[31, 32, 33, 65, 255, 256, 257],
            &[1, 31, 32, 33],
        );
        check::<Modulo998244353, Convolve998244353>(&mut rng, &[8193, 8196], &[4096, 4097]);
        check::<Modulo<1_000_000_009>, Convolve<Modulo<1_000_000_009>>>(
            &mut rng,
            &[8, 9, 16, 17],
            &[1, 2, 3],
        );
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>(
            &mut rng,
            &[1, 64, 65, 257],
            &[0, 1, 23, 24],
        );

        let [c, x] = [Rational::new(3i128, 2), Rational::new(2, 3)];
        let divisor = FormalPowerSeries::from_vec(vec![c, x]);
        for n in 0..=12 {
            let a: FormalPowerSeries<_> = rng
                .random_iter(-5i128..=5)
                .take(n)
                .map(|v| Rational::new(v, 2))
                .collect();
            for deg in 0..=12 {
                let q = a.clone().quotient_prefix(&divisor, deg);
                assert_eq!(q.length(), deg);
                let mut prev = Rational::zero();
                for (i, &v) in q.iter().enumerate() {
                    assert_eq!(c * v + x * prev, a.coeff(i));
                    prev = v;
                }
            }
        }
    }

    #[test]
    fn test_compose() {
        let mut rng = Xorshift::default();
        for n in 0..=36 {
            for m in [0, 1, n, n + 7] {
                let f = Fps998244353::from_vec(rng.random_iter(..).take(m).collect());
                for len in [0, 1, n, n + 3] {
                    let g = Fps998244353::from_vec(rng.random_iter(..).take(len).collect());
                    let mut out = vec![M::zero(); n];
                    for &a in f.iter().rev() {
                        for i in (0..n).rev() {
                            out[i] = g
                                .iter()
                                .take(i + 1)
                                .enumerate()
                                .map(|(j, &x)| out[i - j] * x)
                                .sum();
                            if i == 0 {
                                out[i] += a;
                            }
                        }
                    }
                    assert_eq!(f.compose(&g, n).data, out);
                    if len == n && m == n {
                        DynMIntU32::set_mod(998244353);
                        let convert = |x: &M| DynMIntU32::from(usize::from(*x));
                        let f: Fps<DynModuloU32> = f.iter().map(convert).collect();
                        let g = g.iter().map(convert).collect();
                        assert!(f.compose(&g, n).into_iter().eq(out.iter().map(convert)));
                    }
                }
            }
        }
        // 1 / (1 - 2x / (1 - x)) = 1 + 2x / (1 - 3x).
        for n in [2048, 8194] {
            let f = Fps998244353::from_vec((0..n).map(|i| M::from(2).pow(i)).collect());
            let mut g = Fps998244353::from_vec(vec![M::one(); n]);
            g[0] = M::zero();
            let h = f.compose(&g, n);
            assert_eq!(h[0], M::one());
            let mut expected = M::from(2);
            for &x in &h.data[1..n] {
                assert_eq!(x, expected);
                expected *= M::from(3);
            }
        }
    }

    #[test]
    fn test_progression_evaluation() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 15, 31, 32, 33, 64, 65, 127, 128, 257, 513, 1025] {
            let f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
            for m in [0, 1, n / 2, n, n + 1, 2 * n + 1] {
                for (a, d) in [
                    (M::zero(), M::one()),
                    (M::one(), M::zero()),
                    (rng.random(..), rng.random(..)),
                ] {
                    let values = f.clone().multipoint_evaluation_arithmetic(a, d, m);
                    let geometric = f.clone().multipoint_evaluation_geometric(a, d, m);
                    assert_eq!(values.len(), m);
                    assert_eq!(geometric.len(), m);
                    for i in 0..m {
                        assert_eq!(values[i], f.eval(a + d * M::from(i)));
                        assert_eq!(geometric[i], f.eval(a * d.pow(i)));
                    }
                }
            }
        }
        for (n, m) in [(33, 129), (128, 127)] {
            let f: Fps<Modulo1000000009> = rng.random_iter(..).take(n).collect();
            let a = MInt::from(13usize);
            let r = MInt::from(37usize);
            let values = f.clone().multipoint_evaluation_geometric(a, r, m);
            assert!(values.into_iter().eq((0..m).map(|i| f.eval(a * r.pow(i)))));
        }
    }

    #[test]
    fn test_apply_derivation() {
        let mut rng = Xorshift::default();
        for n in (0..=12).chain([31, 32, 33, 63, 64, 65, 127, 128, 129, 257]) {
            for d in [2, 3, 5, 1 + n / 2, n] {
                let mut eta = Fps998244353::zeros(n);
                for x in eta.iter_mut().skip(d.max(2)) {
                    *x = rng.random(..);
                }
                let b = Fps998244353::from_vec(rng.random_iter(..).take(n + 1).collect());
                for len in [0, 1, n / 2, n + 1] {
                    let f = Fps998244353::from_vec(rng.random_iter(..).take(len).collect());
                    let mut out = vec![M::zero(); n];
                    let mut v = b.prefix_ref(n).data;
                    for (k, &a) in f.iter().take(n).enumerate() {
                        for (x, y) in out.iter_mut().zip(&v) {
                            *x += a * y;
                        }
                        for i in (0..n).rev() {
                            v[i] = (k + 1..i).map(|j| M::from(j) * v[j] * eta[i + 1 - j]).sum();
                        }
                    }
                    assert_eq!(f.apply_derivation(&eta, &b, n).data, out, "{n} {d} {len}");
                }
            }
        }
    }

    #[test]
    fn test_compositional_power() {
        let mut rng = Xorshift::default();
        for n in 0..=1 {
            let f = Fps998244353::from_vec(vec![M::zero(), M::one()]);
            assert_eq!(
                f.compositional_power(0, n),
                (Fps998244353::zeros(n), vec![M::zero(); n])
            );
        }
        for n in (2..=15).chain([16, 17, 24, 31, 32, 33, 47, 64, 65, 97, 129]) {
            for (q, g) in [
                (1, 1),
                (1, 3),
                (2, 2),
                (2, 4),
                (2, n / 4),
                (4, 4),
                (7, 7),
                (17, 17),
                (998244352, 1),
            ] {
                let a = M::from(3).pow(998244352 / q);
                let mut f = Fps998244353::from_vec(rng.random_iter(..).take(n).collect());
                f[0] = M::zero();
                f[1] = a;
                for i in 2..=g.min(n - 1) {
                    f[i] = (M::one() - a) * f[i - 1];
                }
                let mut table = vec![vec![M::zero(); n]; n];
                table[0][0] = M::one();
                for i in 1..n {
                    for j in i..n {
                        table[i][j] = (1..=j + 1 - i).map(|s| table[i - 1][j - s] * f[s]).sum();
                    }
                }
                let apply = |t: &[Vec<M>], v: &[M]| {
                    let mut y = vec![M::zero(); n];
                    for (i, &x) in v.iter().enumerate() {
                        for j in i..n {
                            y[j] += x * t[i][j];
                        }
                    }
                    y
                };
                let k = if n == 32 {
                    1_000_000_000
                } else if n <= 15 {
                    rng.random(0usize..=1_000_000_000)
                } else {
                    n % 7
                };
                let mut row = vec![M::zero(); n];
                row[1] = M::one();
                let mut matrix = table.clone();
                let mut e = k;
                while e != 0 {
                    if e & 1 != 0 {
                        row = apply(&matrix, &row);
                    }
                    e >>= 1;
                    if e != 0 {
                        matrix = matrix.iter().map(|v| apply(&matrix, v)).collect();
                    }
                }
                let (result, col) = f.compositional_power(k, n);
                assert_eq!(result.data, row, "row {n} {q} {g} {k}");
                assert_eq!(col.len(), n);
                for (i, &x) in col.iter().enumerate() {
                    assert_eq!(x, row[n - 1], "col {n} {q} {g} {k} {i}");
                    row = apply(&table, &row);
                }
            }
        }
        // The k-th iterate of a x (1 - q x^q)^(-1/q) is a^k x (1 - k q x^q)^(-1/q).
        for q in [64, 119] {
            let a = M::from(3).pow(998244352 / q);
            let n = 2 + 8 * q;
            let k = 1_000_000_000;
            let iterate = |k| {
                let mut row = Fps998244353::zeros(n);
                row[1] = a.pow(k);
                for j in 1..=8 {
                    row[1 + j * q] =
                        row[1 + (j - 1) * q] * M::from(k) * M::from(1 + (j - 1) * q) / M::from(j);
                }
                row
            };
            let f = iterate(1);
            let (row, col) = f.compositional_power(k, n);
            assert_eq!(row, iterate(k));
            for (i, x) in col.into_iter().enumerate() {
                assert_eq!(x, iterate(k + i)[n - 1]);
            }
        }
    }

    #[test]
    fn test_add_sub() {
        let mut rng = Xorshift::default();
        let cases: Vec<_> = sequence_cases(&mut rng, -1_000_000_000i64..=1_000_000_000, 0..=2048)
            .map(FormalPowerSeries::<_>::from_vec)
            .collect();
        for lhs in &cases {
            for rhs in &cases {
                let actual = lhs - rhs;
                let sum = lhs + rhs;
                assert_eq!(sum.length(), actual.length());
                assert_eq!(actual.length(), lhs.length().max(rhs.length()));
                for (i, &coefficient) in actual.data.iter().enumerate() {
                    let a = lhs.data.get(i).copied().unwrap_or(0);
                    let b = rhs.data.get(i).copied().unwrap_or(0);
                    assert_eq!(coefficient, a - b);
                    assert_eq!(sum[i], a + b);
                }
            }
        }
    }

    #[test]
    fn test_polynomial_pow() {
        for x in integer_cases(i64::MIN..=i64::MAX) {
            for exponent in 0..=i64::BITS {
                if let Some(expected) = x.checked_pow(exponent) {
                    let polynomial = FormalPowerSeries::<_>::from_vec(vec![x]);
                    assert_eq!(
                        polynomial.polynomial_pow(exponent as usize).data,
                        vec![expected]
                    );
                }
            }
        }
        let mut rng = Xorshift::default();
        for values in sequence_cases(&mut rng, -4i64..=4, 0..=32) {
            let coefficients: Vec<_> = values.into_iter().map(M::from).collect();
            let polynomial = FormalPowerSeries::<_>::from_vec(coefficients.clone());
            let mut expected = vec![M::one()];
            for exponent in 0..=16 {
                if exponent != 0 {
                    if coefficients.is_empty() {
                        expected.clear();
                    } else {
                        let mut product = vec![M::zero(); expected.len() + coefficients.len() - 1];
                        for (i, &a) in expected.iter().enumerate() {
                            for (j, &b) in coefficients.iter().enumerate() {
                                product[i + j] += a * b;
                            }
                        }
                        expected = product;
                    }
                }
                assert_eq!(polynomial.polynomial_pow(exponent).data, expected);
            }
        }
    }

    #[test]
    fn test_integer_division() {
        let mut rng = Xorshift::default();
        for n in 0..=20 {
            for m in 1..=20 {
                for leading in [-5, -2, -1, 1, 2, 5] {
                    let a: FormalPowerSeries<i64> = rng.random_iter(-50..=50).take(n).collect();
                    let mut b: FormalPowerSeries<i64> = rng.random_iter(-2..=2).take(m).collect();
                    b[m - 1] = leading;
                    let q = &a / &b;
                    let r = &a % &b;
                    let scaled = &a / leading;
                    assert!(scaled.iter().copied().eq(a.iter().map(|&x| x / leading)));
                    assert_eq!(q.length(), (n + 1).saturating_sub(m));
                    assert_eq!(r.length(), n.min(m - 1));
                    let [x, y] =
                        [&a, &b].map(|f| FormalPowerSeries::<_, ()>::from_vec(f.data.clone()));
                    assert_eq!((&x / &y).data, q.data);
                    assert_eq!((x % y).data, r.data);
                    let product = &q * &b;
                    for i in 0..n {
                        let residual = a[i] - product.coeff(i);
                        if i < m - 1 {
                            assert_eq!(residual, r[i]);
                        } else {
                            assert_eq!((residual + leading * q[i + 1 - m]) / leading, q[i + 1 - m]);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_rational_polynomial() {
        let mut rng = Xorshift::default();
        let x = Rational::new(2, 3);
        let divisor = FormalPowerSeries::from_vec(vec![Rational::one(), x]);
        for n in 0..=10 {
            for _ in 0..32 {
                let a: FormalPowerSeries<_> = rng
                    .random_iter(-2i128..=2)
                    .take(n)
                    .map(|x| Rational::new(x, 2))
                    .collect();
                let mut value = Rational::zero();
                let mut power = Rational::one();
                for &c in &a {
                    value += c * power;
                    power *= x;
                }
                assert_eq!(a.eval(x), value);
                assert_eq!(a.clone().integral().diff(), a);
                let dividend = &a * &divisor - x;
                assert_eq!(&dividend / &divisor, a);
                assert_eq!(dividend % &divisor, FormalPowerSeries::from(-x));
            }
        }
    }

    #[test]
    fn test_rational_series() {
        type Q = Rational<i128>;
        type F = FormalPowerSeries<Q>;
        let mut rng = Xorshift::default();
        for n in 0..=10 {
            for terms in 0..=12 {
                for _ in 0..32 {
                    let mut g: F = rng
                        .random_iter(-2i128..=2)
                        .take(terms)
                        .map(|x| Q::new(x, 2))
                        .collect();
                    if let Some(x) = g.data.first_mut() {
                        *x = Q::zero();
                    }
                    let h = &g + Q::one();
                    let mut inverse = F::zeros(n);
                    let mut exp = F::zeros(n);
                    let mut log = F::zeros(n);
                    let mut p = F::one().resized(n);
                    let mut factorial = Q::one();
                    for k in 0..=n {
                        let sign = if k % 2 == 0 { Q::one() } else { -Q::one() };
                        for i in 0..n {
                            inverse[i] += sign * p[i];
                            exp[i] += p[i] / factorial;
                            if k != 0 {
                                log[i] -= sign * p[i] / Q::new(k as i128, 1);
                            }
                        }
                        assert_eq!(g.pow(k, n), p);
                        factorial *= Q::new(k as i128 + 1, 1);
                        let mut next = F::zeros(n);
                        for i in 0..n {
                            for j in 1..terms.min(n - i) {
                                next[i + j] += p[i] * g[j];
                            }
                        }
                        p = next;
                    }
                    assert_eq!(h.inv(n), inverse);
                    assert_eq!(h.log(n), log);
                    assert_eq!(g.exp(n), exp);
                }
            }
        }
    }

    #[test]
    fn test_sparse_differential_equation() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: ConvolveSteps<T = Vec<T>>,
        {
            let modulus = <T::Base as MIntConvert<usize>>::mod_into();
            let mut rng = Xorshift::default();
            for n in sample_usize(&mut rng, 12, 0..=256, 24) {
                for stride in [1, 2, 7, 32] {
                    let [p, mut q, mut x] = std::array::from_fn(|_| {
                        let mut f = FormalPowerSeries::<T, C>::zeros(n.max(1));
                        for a in f.data.iter_mut().step_by(stride) {
                            *a = T::from(rng.random(0..modulus));
                        }
                        f
                    });
                    q[0] = T::one();
                    x[0] = T::one();
                    let alpha: T = T::from(rng.random(0..modulus));
                    let beta: T = T::from(rng.random(0..modulus));
                    let mut a = vec![T::zero(); n];
                    let mut b = vec![T::zero(); n];
                    for i in 0..n {
                        for j in 0..n - i {
                            a[i + j] += (alpha * T::from(i) + beta * T::from(j)) * p[i] * q[j];
                            b[i + j] += x[i] * q[j];
                        }
                    }
                    let f = FormalPowerSeries::<T, C>::solve_sparse_differential_equation(
                        &p, &q, &x, alpha, beta, n,
                    );
                    assert_eq!(f.length(), n);
                    if n > 0 {
                        assert_eq!(f[0], T::one());
                    }
                    for i in 1..n {
                        let mut residual = T::zero();
                        for j in 0..=i {
                            residual += (a[i - j] - T::from(j) * b[i - j]) * f[j];
                        }
                        assert!(residual.is_zero());
                    }
                }
            }
        }
        check::<M, Convolve998244353>();
        DynMIntU32::set_mod(2_147_483_647);
        check::<DynMIntU32, MIntConvolve<DynModuloU32>>();
    }

    #[test]
    fn test_kth_term_of_linear_recurrence() {
        let mut rng = Xorshift::default();
        for n in 1..=12 {
            for zeros in 0..=n {
                let mut c: Fps998244353 = rng.random_iter(..).take(n - zeros).collect();
                c.resize(n);
                let a: Vec<M> = rng.random_iter(..).take(n).collect();
                let mut terms = a.clone();
                for i in n..4 * n {
                    terms.push(
                        c.iter()
                            .zip(terms[..i].iter().rev())
                            .map(|(&x, &y)| x * y)
                            .sum(),
                    );
                }
                let q = Fps998244353::one() - (c << 1);
                for q in [q.clone(), q.trimmed()] {
                    for k in [n - 1, n, n + 1, 4 * n - 1] {
                        assert_eq!(
                            q.clone().kth_term_of_linear_recurrence(a.clone(), k),
                            terms[k]
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_shift() {
        let mut rng = Xorshift::default();
        for data in sequence_cases(&mut rng, -100..=100i64, 0..=256) {
            let n = data.len();
            let f = FormalPowerSeries::<_>::from_vec(data);
            for k in [0, n / 2, n, n + 1] {
                let expected = &f.data[k.min(n)..];
                assert_eq!((&f >> k).data, expected);
                assert_eq!((f.clone() >> k).data, expected);
                assert_eq!((&f << k) >> k, f);
            }
        }
    }

    #[test]
    fn test_middle_product() {
        fn check<P, C>()
        where
            P: MIntConvert<usize>,
            C: ConvolveSteps<T = Vec<MInt<P>>>,
        {
            let mut rng = Xorshift::default();
            for n in sample_usize(&mut rng, 12, 0..=513, 64) {
                let mut c: FormalPowerSeries<MInt<P>, C> = (0..n)
                    .map(|_| MInt::from(rng.random(0..P::mod_into())))
                    .collect();
                for m in [
                    0,
                    1,
                    3,
                    5,
                    6,
                    7,
                    n / 2,
                    n.saturating_sub(3),
                    n.saturating_sub(4),
                    rng.random(0..=n),
                    n,
                    n + 1,
                ] {
                    let a: FormalPowerSeries<MInt<P>, C> = (0..m)
                        .map(|_| MInt::from(rng.random(0..P::mod_into())))
                        .collect();
                    let expected: Vec<MInt<P>> = (0..(n + 1).saturating_sub(m))
                        .map(|i| (0..m).map(|j| a[j] * c[i + j]).sum())
                        .collect();
                    assert_eq!(c.clone().middle_product(a).data, expected);
                    if m == n {
                        c.data.fill(MInt::zero());
                    } else if n > 0 && m == 7 {
                        c[0] = MInt::zero();
                        c[n - 1] = MInt::zero();
                    }
                }
            }
        }
        check::<Modulo998244353, Convolve998244353>();
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>();
        check::<Modulo97, Convolve<Modulo97>>();
    }

    #[test]
    fn test_interpolate() {
        fn check<P, C>(max_n: usize)
        where
            P: MIntConvert<usize>,
            C: NttReuse<T = Vec<MInt<P>>>,
            C::F: Clone,
        {
            let mut rng = Xorshift::default();
            for n in sample_usize(&mut rng, 16, 0..=max_n, 16) {
                let mut x: Vec<MInt<P>> =
                    (0..n).map(|i| MInt::from(i) - MInt::from(n / 2)).collect();
                rng.shuffle(&mut x);
                let mut f: FormalPowerSeries<MInt<P>, C> = (0..n)
                    .map(|_| MInt::from(rng.random(0..P::mod_into())))
                    .collect();
                if n > 2 && n % 2 == 1 {
                    f[0] = MInt::zero();
                    f[n - 1] = MInt::zero();
                }
                let y: Vec<_> = x.iter().map(|&t| f.eval(t)).collect();
                assert_eq!(FormalPowerSeries::interpolate(&x, &y), f);
                let zero = vec![MInt::zero(); n];
                assert_eq!(FormalPowerSeries::<_, C>::interpolate(&x, &zero).data, zero);
            }
        }
        check::<Modulo998244353, Convolve998244353>(1025);
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>(257);
        check::<Modulo<193>, Convolve<Modulo<193>>>(193);
    }

    #[test]
    fn test_interpolate_geometric() {
        fn check<P, C>(max_n: usize, r: usize)
        where
            P: MIntConvert<usize>,
            C: ConvolveSteps<T = Vec<MInt<P>>>,
        {
            let mut rng = Xorshift::default();
            for n in sample_usize(&mut rng, 20, 0..=max_n, 24)
                .into_iter()
                .chain((192..=194).filter(|&n| n <= max_n))
            {
                let mut f: FormalPowerSeries<MInt<P>, C> = (0..n)
                    .map(|_| MInt::from(rng.random(0..P::mod_into())))
                    .collect();
                if n > 2 && n % 2 == 0 {
                    f[0] = MInt::zero();
                    f[n - 1] = MInt::zero();
                }
                let a = if n % 2 == 0 {
                    -MInt::one()
                } else {
                    MInt::from(7usize)
                };
                let ratio = MInt::from(r);
                let y = std::iter::successors(Some(a), |&x| Some(x * ratio))
                    .take(n)
                    .map(|x| f.eval(x))
                    .collect();
                assert_eq!(FormalPowerSeries::interpolate_geometric(a, ratio, y), f);
            }
        }
        check::<Modulo998244353, Convolve998244353>(1025, 3);
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>(257, 13);
        check::<Modulo97, Convolve<Modulo97>>(96, 5);
        check::<Modulo<1_073_479_681>, Convolve<Modulo<1_073_479_681>>>(65, 11);
        check::<Modulo<2_013_265_921>, MIntConvolve<Modulo<2_013_265_921>>>(65, 31);
        for n in 0..=2 {
            let y: Vec<_> = (0..n).map(|i| M::from(i + 2)).collect();
            let a = if n == 2 { M::from(7) } else { M::zero() };
            let f = Fps998244353::interpolate_geometric(a, M::zero(), y.clone());
            for (i, y) in y.into_iter().enumerate() {
                assert_eq!(f.eval(if i == 0 { a } else { M::zero() }), y);
            }
        }
    }

    #[test]
    fn test_shift_of_sampling_points() {
        fn check<P, C>(max_n: usize)
        where
            P: MIntConvert<usize>,
            C: ConvolveSteps<T = Vec<MInt<P>>>,
        {
            let mut rng = Xorshift::default();
            for n in sample_usize(&mut rng, 16, 0..=max_n, 16)
                .into_iter()
                .chain([192, 193, 194].into_iter().filter(|&n| n <= max_n))
            {
                let mut f: FormalPowerSeries<MInt<P>, C> = (0..n)
                    .map(|_| MInt::from(rng.random(0..P::mod_into())))
                    .collect();
                if n > 1 && n % 2 == 1 {
                    f[0] = MInt::zero();
                    f[n - 1] = MInt::zero();
                }
                let samples: Vec<_> = (0..n).map(|i| f.eval(MInt::from(i))).collect();
                for (c, count) in [
                    (0, 0),
                    (n / 2, n + 3),
                    (n, 1),
                    (P::mod_into() - n / 2, 2 * n + 5),
                ] {
                    let actual = FormalPowerSeries::<_, C>::shift_of_sampling_points(
                        &samples,
                        MInt::from(c),
                        count,
                    );
                    let expected: Vec<_> = (0..count).map(|i| f.eval(MInt::from(c + i))).collect();
                    assert_eq!(actual, expected);
                }
            }
        }
        check::<Modulo998244353, Convolve998244353>(513);
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>(257);
        check::<Modulo97, Convolve<Modulo97>>(97);
    }

    #[test]
    fn test_newton_basis() {
        fn check<P, C>(limit: usize)
        where
            P: MIntConvert<usize>,
            C: ConvolveSteps<T = Vec<MInt<P>>>,
        {
            let mut rng = Xorshift::default();
            for n in sample_usize(&mut rng, 16, 0..=limit, 24)
                .into_iter()
                .chain([95, 96, 97].into_iter().filter(|&n| n <= limit))
            {
                let mut points: Vec<_> = (0..n)
                    .map(|_| MInt::<P>::from(rng.random(0..P::mod_into())))
                    .collect();
                for x in points.iter_mut().step_by(3) {
                    *x = MInt::zero();
                }
                let mut coeff: Vec<_> = (0..n)
                    .map(|_| MInt::from(rng.random(0..P::mod_into())))
                    .collect();
                if n > 1 && n % 2 == 0 {
                    coeff[0] = MInt::zero();
                    coeff[n - 1] = MInt::zero();
                }
                let mut f = FormalPowerSeries::<MInt<P>, C>::zeros(n);
                for i in (0..n).rev() {
                    for j in (1..n - i).rev() {
                        f[j] = f[j - 1] - f[j] * points[i];
                    }
                    f[0] = coeff[i] - f[0] * points[i];
                }
                assert_eq!(f.into_newton_basis(&points), coeff);
            }
        }
        check::<Modulo998244353, Convolve998244353>(1025);
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>(257);
        check::<Modulo97, Convolve<Modulo97>>(257);
    }

    #[test]
    fn test_product_of_differences() {
        fn check<P, C>(sizes: impl IntoIterator<Item = usize>)
        where
            P: MIntConvert<usize>,
            C: NttReuse<T = Vec<MInt<P>>>,
            C::F: Clone,
        {
            for n in sizes {
                let mut xs: Vec<MInt<P>> = (0..n).map(|i| MInt::from(i * i)).collect();
                let mut expected = MInt::one();
                for i in 0..n {
                    for j in 0..i {
                        expected *= xs[j] - xs[i];
                    }
                }
                let product = FormalPowerSeries::<_, C>::product_of_differences;
                assert_eq!(product(&xs), expected);
                if n >= 2 {
                    xs[n - 1] = xs[0];
                    assert!(product(&xs).is_zero());
                }
            }
        }
        let sizes = sample_usize(&mut Xorshift::default(), 16, 0..=1027, 32);
        check::<Modulo998244353, Convolve998244353>(sizes.into_iter().chain(799..=801));
        check::<Modulo998244353, MIntConvolve<Modulo998244353>>(1535..=1537);
        check::<Modulo<1_000_000_007>, Convolve<Modulo<1_000_000_007>>>([801]);
    }

    #[test]
    fn test_falling_factorial_samples() {
        let mut rng = Xorshift::default();
        for n in sample_usize(&mut rng, 20, 0..=1025, 32) {
            let mut f: Fps998244353 = rng.random_iter(..).take(n).collect();
            if n > 1 && n % 2 == 0 {
                f[0] = M::zero();
                f[n - 1] = M::zero();
            }
            let expected: Vec<_> = (0..n)
                .map(|x| {
                    let mut value = M::zero();
                    for i in (0..=x).rev() {
                        value = value * M::from(x - i) + f[i];
                    }
                    value
                })
                .collect();
            assert_eq!(f.clone().falling_factorial_to_samples(), expected);
            assert_eq!(Fps998244353::from_samples_to_falling_factorial(expected), f);
        }
    }

    #[test]
    fn test_polynomial_prefix_sum() {
        fn check<P, C>(max_n: usize)
        where
            P: MIntConvert<usize>,
            C: ConvolveSteps<T = Vec<MInt<P>>>,
        {
            let mut rng = Xorshift::default();
            for n in sample_usize(&mut rng, 20, 0..=max_n, 32) {
                let mut f: FormalPowerSeries<MInt<P>, C> = (0..n)
                    .map(|_| MInt::from(rng.random(0..P::mod_into())))
                    .collect();
                if n > 1 && n % 2 == 0 {
                    f[0] = MInt::zero();
                    f[n - 1] = MInt::zero();
                }
                let g = f.clone().polynomial_prefix_sum();
                assert_eq!(g.length(), n + 1);
                let mut sum = MInt::zero();
                for i in (0..=n).map(MInt::from) {
                    assert_eq!(g.eval(i), sum);
                    sum += f.eval(i);
                }
            }
        }
        check::<Modulo998244353, Convolve998244353>(513);
        check::<Modulo97, Convolve<Modulo97>>(96);
    }

    #[test]
    fn test_faulhaber() {
        let mut rng = Xorshift::default();
        for k in sample_usize(&mut rng, 20, 0..=513, 32) {
            let f = Fps998244353::faulhaber(k);
            assert_eq!(f.length(), k + 2);
            let mut sum = M::zero();
            for i in 0..=k + 1 {
                if i > 0 {
                    sum += M::from(i).pow(k);
                }
                assert_eq!(f.eval(M::from(i)), sum);
            }
        }
    }

    #[test]
    fn test_quotient_range() {
        fn check<P, C>(max_d: usize)
        where
            P: MIntConvert<usize>,
            C: NttReuse<T = Vec<MInt<P>>>,
        {
            let mut rng = Xorshift::default();
            for d in sample_usize(&mut rng, 8, 0..=max_d, 12) {
                let mut q: FormalPowerSeries<MInt<P>, C> = (0..=d)
                    .map(|_| MInt::from(rng.random(1..P::mod_into())))
                    .collect();
                q[0] = if d % 2 == 0 {
                    MInt::from(7usize)
                } else {
                    -MInt::one()
                };
                q.resize(d + 3);
                for n in [0, d, 2 * d + 1] {
                    let mut p: FormalPowerSeries<MInt<P>, C> = (0..n)
                        .map(|_| MInt::from(rng.random(0..P::mod_into())))
                        .collect();
                    if n > d && n > 2 {
                        p[0] = MInt::zero();
                        p[n - 1] = MInt::zero();
                    }
                    let mut expected = Vec::new();
                    for i in 0..6 * d + 19 {
                        let mut x = p.coeff(i);
                        for j in 1..=i.min(d) {
                            x -= q[j] * expected[i - j];
                        }
                        expected.push(x / q[0]);
                    }
                    for range in [
                        0..0,
                        0..n,
                        n..n + 1,
                        2 * d..4 * d + 7,
                        4 * d + 7..6 * d + 19,
                    ] {
                        let actual = p.clone().quotient_range(q.clone(), range.clone());
                        assert_eq!(actual.data, expected[range], "{d} {n}");
                    }
                }
            }
        }
        check::<Modulo998244353, Convolve998244353>(257);
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>(65);
        check::<Modulo97, Convolve<Modulo97>>(65);
        let r = usize::MAX;
        let v = M::from(7).inv();
        for d in [2, 32, 33, 63, 64, 65, 128, 129, 256, 511, 512, 513] {
            let q = (Fps998244353::one() - (Fps998244353::from(M::from(3)) << d)) * M::from(7);
            for range in [r - 3 * d..r, r - d / 2..r] {
                let actual = Fps998244353::one().quotient_range(q.clone(), range.clone());
                for (i, x) in range.zip(actual) {
                    let expected = if i.is_multiple_of(d) {
                        M::from(3).pow(i / d) * v
                    } else {
                        M::zero()
                    };
                    assert_eq!(x, expected);
                }
            }
        }
    }

    #[test]
    fn test_consecutive_terms_of_linear_recurrence() {
        let mut rng = Xorshift::default();
        for n in sample_usize(&mut rng, 16, 0..=257, 16) {
            let mut q: Fps998244353 = rng.random_iter(..).take(n + 1).collect();
            q[0] = M::one();
            let a: Vec<M> = rng.random_iter(..).take(n).collect();
            for d in [n, n / 2, 0] {
                q.data[d + 1..].fill(M::zero());
                let mut terms = a.clone();
                for i in n..5 * n + 4 {
                    terms.push((1..=d).map(|j| -q[j] * terms[i - j]).sum());
                }
                for range in [
                    0..0,
                    0..n,
                    n.saturating_sub(1)..n + 2,
                    n..2 * n,
                    3 * n + 1..5 * n + 4,
                ] {
                    assert_eq!(
                        q.clone()
                            .consecutive_terms_of_linear_recurrence(a.clone(), range.clone()),
                        terms[range]
                    );
                }
            }
        }
    }

    #[test]
    fn test_sin_cos() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficientSqrt + Copy + Debug,
            C: NttReuse<T = Vec<T>>,
            C::F: Clone,
        {
            let p = T::Base::mod_into();
            let mut rng = Xorshift::default();
            for n in [0, 1, 2, 3, 33, 64, 65, 127, 128, 129, 193, 256, 257, 513]
                .into_iter()
                .filter(|&n| n <= p)
            {
                for len in [0, n / 3, n + 2]
                    .into_iter()
                    .filter(|&len| n <= 257 || len > n)
                {
                    let f: FormalPowerSeries<T, C> = (0..len)
                        .map(|i| match i {
                            0 => T::zero(),
                            1 => -T::one(),
                            _ if len < n && i + 2 >= len => T::zero(),
                            _ => T::from(rng.random(0..p)),
                        })
                        .collect();
                    let (s, c) = f.sin_cos(n);
                    assert_eq!((s.length(), c.length()), (n, n));
                    if n == 0 {
                        continue;
                    }
                    assert_eq!((s[0], c[0]), (T::zero(), T::one()));
                    for k in 1..n {
                        let mut ds = T::zero();
                        let mut dc = T::zero();
                        for i in 1..=k.min(len.saturating_sub(1)) {
                            let x = f[i] * T::from(i);
                            ds += c[k - i] * x;
                            dc -= s[k - i] * x;
                        }
                        assert_eq!((s[k] * T::from(k), c[k] * T::from(k)), (ds, dc));
                    }
                }
            }
        }
        check::<M, Convolve998244353>();
        check::<MInt<Modulo<193>>, Convolve<Modulo<193>>>();
        for p in [2, 257, 4294967291] {
            DynMIntU32::set_mod(p);
            check::<DynMIntU32, MIntConvolve<DynModuloU32>>();
        }
    }

    #[test]
    fn test_compose_mobius() {
        fn check<C>()
        where
            C: ConvolveSteps<T = Vec<M>>,
        {
            let mut rng = Xorshift::default();
            for n in [0, 1, 2, 3, 56, 57, 104, 105, 257] {
                for (a, b, c, d) in [
                    (2, 3, 5, 7),
                    (2, 3, 0, 7),
                    (2, 3, 5, 0),
                    (0, 0, 0, 0),
                    (3, 6, 1, 2),
                    (2, 0, 0, 0),
                    (0, 2, 1, 0),
                ] {
                    let [a, b, c, d] = [a, b, c, d].map(M::from);
                    let mut f: FormalPowerSeries<M, C> = rng.random_iter(..).take(n).collect();
                    if n > 2 && n % 2 == 1 {
                        f[0] = M::zero();
                        f[n - 1] = M::zero();
                    }
                    let g = f.clone().compose_mobius(a, b, c, d);
                    assert_eq!(g.length(), n);
                    for x in (0..n).map(M::from) {
                        let mut y = M::zero();
                        let mut power = M::one();
                        for &t in f.iter().rev() {
                            y = y * (a * x + b) + t * power;
                            power *= c * x + d;
                        }
                        assert_eq!(g.eval(x), y);
                    }
                }
            }
        }
        check::<Convolve998244353>();
        check::<MIntConvolve<Modulo998244353>>();
    }

    #[test]
    fn test_compose_x_plus_reciprocal() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: ConvolveSteps<T = Vec<T>>,
        {
            let p = T::Base::mod_into();
            let mut rng = Xorshift::default();
            for n in [0, 1, 2, 3, 1024, 1025, 2048, 2050] {
                let mut f: FormalPowerSeries<T, C> =
                    rng.random_iter(0..p).map(T::from).take(n).collect();
                if n > 3 && n % 2 == 1 {
                    f[n - 1] = T::zero();
                }
                let mut expected = vec![T::zero(); (2 * n).saturating_sub(1)];
                let mut row = vec![T::one()];
                for (i, &x) in f.iter().enumerate() {
                    for (j, &b) in row.iter().enumerate() {
                        expected[n - 1 - i + 2 * j] += b * x;
                    }
                    row.push(T::one());
                    for j in (1..=i).rev() {
                        row[j] = row[j] + row[j - 1];
                    }
                }
                assert_eq!(f.compose_x_plus_reciprocal().data, expected);
            }
        }
        check::<M, Convolve998244353>();
        DynMIntU32::set_mod(4099);
        check::<DynMIntU32, MIntConvolve<DynModuloU32>>();
    }

    #[test]
    fn test_compose_exp() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: NttReuse<T = Vec<T>>,
            C::F: Clone,
        {
            let p = T::Base::mod_into();
            let mut rng = Xorshift::default();
            for n in [0, 1, 2, 3, 16, 33, 80, 81, 193, 257, 768, 769]
                .into_iter()
                .filter(|&n| n <= p)
            {
                let len = (n + 3).min(p);
                for c in [T::zero(), T::one(), -T::from(17)] {
                    let f: FormalPowerSeries<T, C> = (0..n)
                        .map(|i| {
                            if n % 6 == 0 && (i == 0 || i + 2 >= n) {
                                T::zero()
                            } else {
                                T::from(rng.random(0..p))
                            }
                        })
                        .collect();
                    let mut expected = FormalPowerSeries::<T, C>::zeros(len);
                    for (i, &x) in f.iter().enumerate() {
                        let mut term = x;
                        let step = c * T::from(i);
                        for y in &mut expected {
                            *y += term;
                            term *= step;
                        }
                    }
                    let mut fact = T::one();
                    for (j, y) in expected.iter_mut().enumerate() {
                        *y /= fact;
                        fact *= T::from(j + 1);
                    }
                    for deg in [0, n / 2, n, len] {
                        assert_eq!(f.compose_exp(c, deg).data, expected.data[..deg]);
                    }
                    if !c.is_zero() {
                        assert_eq!(expected.prefix(n).inverse_compose_exp(c), f);
                    }
                }
            }
        }
        check::<M, Convolve998244353>();
        DynMIntU32::set_mod(1000000007);
        check::<DynMIntU32, MIntConvolve<DynModuloU32>>();
        check::<MInt<Modulo<257>>, Convolve<Modulo<257>>>();
    }

    #[test]
    fn test_product_geometric() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 7, 16, 64, 129] {
            for k in [0, 1, 2, 3, 4, 7] {
                let mut f: Fps998244353 = rng.random_iter(..).take(n).collect();
                for (r, z) in [
                    (0, 0),
                    (1, 0),
                    (-1, 0),
                    (7, 0),
                    (7, 1),
                    (-1, 3),
                    (0, 4),
                    (7, n),
                ] {
                    f.data[..z.min(n)].fill(M::zero());
                    let mut expected = Fps998244353::one().resized(n + 3);
                    for i in 0..k {
                        let mut next = Fps998244353::zeros(n + 3);
                        for (j, &x) in f.iter().enumerate() {
                            let x = x * M::from(r).pow(i * j);
                            for (v, y) in next.data[j..].iter_mut().zip(&expected) {
                                *v += x * y;
                            }
                        }
                        expected = next;
                    }
                    for deg in [0, n / 2, n + 3] {
                        let result = f.product_geometric(M::from(r), k, deg);
                        assert_eq!(result.data, expected.data[..deg]);
                    }
                }
            }
        }
    }

    #[test]
    fn test_product_linear_powers() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 7, 16, 17, 32, 33, 65, 257] {
            for deg in [0, 1, n / 3, n, 2 * n + 1] {
                let mut f = Fps998244353::one().resized(deg);
                let mut factors = vec![(M::zero(), M::zero(), 0)];
                for i in 0..n {
                    let a = if i == 2 && deg > n {
                        M::zero()
                    } else {
                        rng.random(..)
                    };
                    let b = if i == 3 { M::zero() } else { rng.random(..) };
                    let mut k = rng.random(1..=5isize);
                    if !a.is_zero() && i % 3 == 0 {
                        k = -k;
                    }
                    factors.push((a, b, k));
                    for _ in 0..k.unsigned_abs() {
                        if k < 0 {
                            let mut prev = M::zero();
                            for x in &mut f {
                                *x = (*x - prev * b) / a;
                                prev = *x;
                            }
                        } else {
                            for j in (0..deg).rev() {
                                f[j] = f[j] * a + if j == 0 { M::zero() } else { f[j - 1] * b };
                            }
                        }
                    }
                }
                assert_eq!(Fps998244353::product_linear_powers(factors, deg), f);
            }
        }
        let x = |k| (M::zero(), M::one(), k);
        for (factors, expected) in [
            (vec![x(4), x(3)], Fps998244353::one() << 7),
            (vec![x(5), x(3)], Fps998244353::zeros(8)),
            (vec![x(isize::MAX)], Fps998244353::zeros(8)),
        ] {
            assert_eq!(Fps998244353::product_linear_powers(factors, 8), expected);
        }
        for k in [isize::MIN, isize::MAX] {
            let f = Fps998244353::product_linear_powers([(M::from(3), M::from(7), k)], 2);
            let a = M::from(3).pow(k.rem_euclid(998244352) as usize);
            assert_eq!(f[0], a);
            assert_eq!(
                f[1],
                M::from(k.rem_euclid(998244353)) * M::from(7) * a / M::from(3)
            );
        }
    }

    #[test]
    fn test_composed_product_and_sum() {
        fn check<T, C>()
        where
            T: FormalPowerSeriesCoefficient + Copy + Debug,
            C: NttReuse<T = Vec<T>>,
            C::F: Clone,
        {
            let from_roots = |roots: &[T]| {
                let mut f = FormalPowerSeries::<T, C>::one();
                for &x in roots {
                    f.data.push(T::zero());
                    for i in (1..f.length()).rev() {
                        f[i] = f[i] - x * f[i - 1];
                    }
                }
                f
            };
            let p = T::Base::mod_into();
            let mut rng = Xorshift::default();
            for n in [0, 1, 2, 3, 8, 17, 32] {
                for m in [0, 1, 3, 8, 17, 32] {
                    let mut roots = rng.random_iter(0..p).map(T::from);
                    let mut a: Vec<_> = roots.by_ref().take(n).collect();
                    let b: Vec<_> = roots.take(m).collect();
                    if n > 2 {
                        a[0] = T::zero();
                        a[1] = a[2];
                    }
                    let (f, g) = (from_roots(&a), from_roots(&b));
                    let mut products = Vec::new();
                    let mut sums = Vec::new();
                    for &x in &a {
                        for &y in &b {
                            products.push(x * y);
                            sums.push(x + y);
                        }
                    }
                    let (product, sum) = (from_roots(&products), from_roots(&sums));
                    for deg in [0, 1, 2, (n + m) / 2, n * m + 1, n * m + 7] {
                        let deg = deg.min(p);
                        assert_eq!(f.composed_product(&g, deg), product.clone().resized(deg));
                        assert_eq!(f.composed_sum(&g, deg), sum.clone().resized(deg));
                    }
                }
            }
        }
        check::<M, Convolve998244353>();
        check::<MInt<Modulo<193>>, Convolve<Modulo<193>>>();
    }
}
