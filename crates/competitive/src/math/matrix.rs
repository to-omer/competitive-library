use super::{Field, Invertible, Ring, SemiRing};
#[cfg(target_arch = "x86_64")]
use super::{SimdBackend, simd_backend};
use std::{
    borrow::Cow,
    fmt::{self, Debug},
    marker::PhantomData,
    ops::{Add, AddAssign, Index, IndexMut, Mul, MulAssign, Neg, Sub, SubAssign},
};

pub struct Matrix<R, D = Vec<Vec<<R as SemiRing>::T>>>
where
    R: SemiRing,
{
    pub shape: (usize, usize),
    pub data: D,
    _marker: PhantomData<fn() -> R>,
}

impl<R, D> Debug for Matrix<R, D>
where
    R: SemiRing,
    D: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Matrix")
            .field("shape", &self.shape)
            .field("data", &self.data)
            .field("_marker", &self._marker)
            .finish()
    }
}

impl<R, D> Clone for Matrix<R, D>
where
    R: SemiRing,
    D: Clone,
{
    fn clone(&self) -> Self {
        Self {
            shape: self.shape,
            data: self.data.clone(),
            _marker: self._marker,
        }
    }
}

impl<R, D> PartialEq for Matrix<R, D>
where
    R: SemiRing,
    D: PartialEq,
{
    fn eq(&self, other: &Self) -> bool {
        self.shape == other.shape && self.data == other.data
    }
}

impl<R, D> Eq for Matrix<R, D>
where
    R: SemiRing,
    D: Eq,
{
}

impl<R> Matrix<R>
where
    R: SemiRing,
{
    pub fn new(shape: (usize, usize), z: R::T) -> Self {
        Self {
            shape,
            data: vec![vec![z; shape.1]; shape.0],
            _marker: PhantomData,
        }
    }

    pub fn from_vec(data: Vec<Vec<R::T>>) -> Self {
        let shape = (data.len(), data.first().map(Vec::len).unwrap_or_default());
        assert!(data.iter().all(|r| r.len() == shape.1));
        Self {
            shape,
            data,
            _marker: PhantomData,
        }
    }

    /// Keeps a row-major buffer contiguous for indexing and multiplication.
    /// Use `from_vec` for row operations such as elimination or inversion.
    pub fn from_flat(shape: (usize, usize), data: Vec<R::T>) -> Matrix<R, Box<[R::T]>> {
        assert_eq!(shape.0.checked_mul(shape.1), Some(data.len()));
        Matrix {
            shape,
            data: data.into_boxed_slice(),
            _marker: PhantomData,
        }
    }

    pub fn new_with(shape: (usize, usize), mut f: impl FnMut(usize, usize) -> R::T) -> Self {
        let data = (0..shape.0)
            .map(|i| (0..shape.1).map(|j| f(i, j)).collect())
            .collect();
        Self {
            shape,
            data,
            _marker: PhantomData,
        }
    }

    pub fn zeros(shape: (usize, usize)) -> Self {
        Self {
            shape,
            data: vec![vec![R::zero(); shape.1]; shape.0],
            _marker: PhantomData,
        }
    }

    pub fn eye(shape: (usize, usize)) -> Self {
        let mut data = vec![vec![R::zero(); shape.1]; shape.0];
        for (i, d) in data.iter_mut().enumerate().take(shape.1) {
            d[i] = R::one();
        }
        Self {
            shape,
            data,
            _marker: PhantomData,
        }
    }

    pub fn transpose(&self) -> Self {
        Self::new_with((self.shape.1, self.shape.0), |i, j| self[j][i].clone())
    }

    pub fn map<S, F>(&self, mut f: F) -> Matrix<S>
    where
        S: SemiRing,
        F: FnMut(&R::T) -> S::T,
    {
        Matrix::<S>::new_with(self.shape, |i, j| f(&self[i][j]))
    }

    pub fn add_row_with(&mut self, mut f: impl FnMut(usize, usize) -> R::T) {
        self.data
            .push((0..self.shape.1).map(|j| f(self.shape.0, j)).collect());
        self.shape.0 += 1;
    }

    pub fn add_col_with(&mut self, mut f: impl FnMut(usize, usize) -> R::T) {
        for i in 0..self.shape.0 {
            self.data[i].push(f(i, self.shape.1));
        }
        self.shape.1 += 1;
    }

    pub fn pairwise_assign<F>(&mut self, other: &Self, mut f: F)
    where
        F: FnMut(&mut R::T, &R::T),
    {
        assert_eq!(self.shape, other.shape);
        for i in 0..self.shape.0 {
            for j in 0..self.shape.1 {
                f(&mut self[i][j], &other[i][j]);
            }
        }
    }
}

#[derive(Debug)]
pub struct SystemOfLinearEquationsSolution<R>
where
    R: Field<Additive: Invertible, Multiplicative: Invertible>,
{
    pub particular: Vec<R::T>,
    pub basis: Vec<Vec<R::T>>,
}

impl<R> Matrix<R>
where
    R: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
{
    fn eliminate<const DETERMINANT: bool>(
        &mut self,
        mut swap: impl FnMut(usize, usize),
    ) -> (usize, R::T) {
        let (n, m) = self.shape;
        let mut rank = 0;
        let mut determinant = R::one();
        let mut negative = false;
        for first in (0..m).step_by(64) {
            if rank == n {
                break;
            }
            let end = (first + 64).min(m);
            let start = rank;
            let mut pivots = Vec::new();
            let mut panel = vec![vec![R::zero(); end - first]; end - first];
            for col in first..end {
                if panel[col - first][..col - first]
                    .iter()
                    .any(|x| !R::is_zero(x))
                {
                    for row in &mut self.data[rank..] {
                        let value =
                            R::dot_product(&row[first..col], &panel[col - first][..col - first]);
                        R::sub_assign(&mut row[col], &value);
                    }
                }
                let Some(pivot) = (rank..n).find(|&i| !R::is_zero(&self[i][col])) else {
                    continue;
                };
                if pivot != rank {
                    self.data.swap(rank, pivot);
                    swap(rank, pivot);
                    negative = !negative;
                }
                if DETERMINANT {
                    R::mul_assign(&mut determinant, &self[rank][col]);
                }
                let inv = R::inv(&self[rank][col]);
                let row = &mut self.data[rank];
                for c in col + 1..end {
                    let value = R::dot_product(&row[first..col], &panel[c - first][..col - first]);
                    R::sub_assign(&mut row[c], &value);
                    panel[c - first][col - first] = row[c].clone();
                }
                for row in &mut self.data[rank + 1..] {
                    R::mul_assign(&mut row[col], &inv);
                }
                pivots.push(col);
                rank += 1;
                if rank == n {
                    break;
                }
            }
            for i in start..if rank - start < 32 { n } else { rank } {
                let (upper, lower) = self.data.split_at_mut(i);
                let row = &mut lower[0];
                for (j, &col) in pivots[..(i - start).min(pivots.len())].iter().enumerate() {
                    if R::is_zero(&row[col]) {
                        continue;
                    }
                    let factor = R::neg(&row[col]);
                    R::add_scaled_assign(&mut row[end..], &upper[start + j][end..], &factor);
                }
            }
            if rank < n
                && end < m
                && rank - start >= 32
                && self.data[rank..]
                    .iter()
                    .any(|row| pivots.iter().any(|&col| !R::is_zero(&row[col])))
            {
                let lower = Self::new_with((n - rank, rank - start), |i, j| {
                    R::neg(&self[rank + i][pivots[j]])
                });
                let upper = Self::new_with((rank - start, m - end), |i, j| {
                    self[start + i][end + j].clone()
                });
                let update = &lower * &upper;
                for (row, update) in self.data[rank..].iter_mut().zip(update.data) {
                    for (x, y) in row[end..].iter_mut().zip(update) {
                        R::add_assign(x, &y);
                    }
                }
            }
            for (i, &col) in pivots.iter().enumerate() {
                for row in &mut self.data[start + i + 1..] {
                    row[col] = R::zero();
                }
            }
            if DETERMINANT && rank < end {
                return (rank, R::zero());
            }
        }
        if DETERMINANT && negative {
            determinant = R::neg(&determinant);
        }
        (rank, determinant)
    }

    /// f: (row, pivot_row, col)
    pub fn row_reduction_with<F>(&mut self, normalize: bool, mut f: F)
    where
        F: FnMut(usize, usize, usize),
    {
        let (n, m) = self.shape;
        let mut c = 0;
        for r in 0..n {
            loop {
                if c >= m {
                    return;
                }
                if let Some(pivot) = (r..n).find(|&p| !R::is_zero(&self[p][c])) {
                    f(r, pivot, c);
                    self.data.swap(r, pivot);
                    break;
                };
                c += 1;
            }
            let d = R::inv(&self[r][c]);
            if normalize {
                for value in &mut self[r][c..m] {
                    R::mul_assign(value, &d);
                }
            }
            for i in (0..n).filter(|&i| i != r) {
                let mut e = self[i][c].clone();
                if !normalize {
                    R::mul_assign(&mut e, &d);
                }
                for j in c..m {
                    let e = R::mul(&e, &self[r][j]);
                    R::sub_assign(&mut self[i][j], &e);
                }
            }
            c += 1;
        }
    }

    pub fn row_reduction(&mut self, normalize: bool) {
        self.row_reduction_with(normalize, |_, _, _| {});
    }

    pub fn rank(&mut self) -> usize {
        self.eliminate::<false>(|_, _| {}).0
    }

    pub fn determinant(&mut self) -> R::T {
        assert_eq!(self.shape.0, self.shape.1);
        self.eliminate::<true>(|_, _| {}).1
    }

    /// Returns a particular solution and a nullspace basis. For implicit square systems,
    /// black_box_linear_equation needs only matrix-vector products.
    pub fn solve_system_of_linear_equations(
        &self,
        b: &[R::T],
    ) -> Option<SystemOfLinearEquationsSolution<R>> {
        assert_eq!(self.shape.0, b.len());
        let m = self.shape.1;
        let mut a = Self::new_with((self.shape.0, m + 1), |i, j| {
            if j == m {
                b[i].clone()
            } else {
                self[i][j].clone()
            }
        });
        let rank = a.eliminate::<false>(|_, _| {}).0;
        let mut pivots = Vec::with_capacity(rank);
        let mut b = Vec::with_capacity(rank);
        for row in &a.data[..rank] {
            let c = row.iter().position(|x| !R::is_zero(x)).unwrap();
            if c == m {
                return None;
            }
            pivots.push(c);
            b.push(row[m].clone());
        }

        let mut free = Vec::with_capacity(m - rank);
        let mut pivot = 0;
        for c in 0..m {
            if pivot < rank && pivots[pivot] == c {
                pivot += 1;
            } else {
                free.push(c);
            }
        }
        let mut coefficients: Vec<Vec<_>> = (0..rank)
            .map(|i| free.iter().map(|&c| a[i][c].clone()).collect())
            .collect();
        for k in (0..rank).rev() {
            let c = pivots[k];
            let inv = R::inv(&a[k][c]);
            R::mul_assign(&mut b[k], &inv);
            let pivot_b = b[k].clone();
            let (upper, lower) = coefficients.split_at_mut(k);
            let pivot_coefficients = &mut lower[0];
            for x in pivot_coefficients.iter_mut() {
                R::mul_assign(x, &inv);
            }
            for ((row, value), coefficients) in a.data[..k].iter_mut().zip(&mut b[..k]).zip(upper) {
                if R::is_zero(&row[c]) {
                    continue;
                }
                let factor = row[c].clone();
                row[c] = R::zero();
                R::sub_assign(value, &R::mul(&factor, &pivot_b));
                R::add_scaled_assign(coefficients, pivot_coefficients, &R::neg(&factor));
            }
        }

        let mut particular = vec![R::zero(); m];
        for i in 0..rank {
            particular[pivots[i]] = b[i].clone();
        }
        let mut basis = Vec::with_capacity(free.len());
        for (j, &c) in free.iter().enumerate() {
            let mut vector = vec![R::zero(); m];
            vector[c] = R::one();
            for i in 0..rank {
                vector[pivots[i]] = R::neg(&coefficients[i][j]);
            }
            basis.push(vector);
        }
        Some(SystemOfLinearEquationsSolution { particular, basis })
    }

    pub fn inverse(&self) -> Option<Matrix<R>> {
        assert_eq!(self.shape.0, self.shape.1);
        if self.shape.0 < 64 {
            return self.inverse_by_elimination::<false>();
        }
        #[cfg(target_arch = "x86_64")]
        if let Some(kernel) = simd::Kernel::new::<R>() {
            // SAFETY: Kernel::new checked AVX2.
            return unsafe { kernel.inverse::<R, false>(self) };
        }
        self.inverse_by_blocks()
    }

    /// Transpose of the cofactor matrix, including for singular square matrices.
    pub fn adjugate(&self) -> Self {
        assert_eq!(self.shape.0, self.shape.1);
        #[cfg(target_arch = "x86_64")]
        if self.shape.0 >= 64
            && let Some(kernel) = simd::Kernel::new::<R>()
        {
            // SAFETY: Kernel::new checked AVX2.
            return unsafe { kernel.inverse::<R, true>(self).unwrap() };
        }
        self.inverse_by_elimination::<true>().unwrap()
    }

    pub fn characteristic_polynomial(&mut self) -> Vec<R::T> {
        let n = self.shape.0;
        if n == 0 {
            return vec![R::one()];
        }
        assert!(self.data.iter().all(|a| a.len() == n));
        for j in 0..(n - 1) {
            if let Some(x) = ((j + 1)..n).find(|&x| !R::is_zero(&self[x][j])) {
                self.data.swap(j + 1, x);
                self.data.iter_mut().for_each(|a| a.swap(j + 1, x));
                let inv = R::inv(&self[j + 1][j]);
                let mut v = vec![];
                let src = std::mem::take(&mut self[j + 1]);
                for a in self.data[(j + 2)..].iter_mut() {
                    let mul = R::mul(&a[j], &inv);
                    R::add_scaled_assign(&mut a[j..], &src[j..], &R::neg(&mul));
                    v.push(mul);
                }
                self[j + 1] = src;
                for a in self.data.iter_mut() {
                    let v = R::dot_product(&a[(j + 2)..], &v);
                    R::add_assign(&mut a[j + 1], &v);
                }
            }
        }
        // dp[k][j - k] stores [x^k] det(xI - A[..j, ..j]).
        let mut dp: Vec<Vec<R::T>> = (0..=n).map(|i| Vec::with_capacity(n + 1 - i)).collect();
        dp[0].push(R::one());
        for i in 0..n {
            let mut c = vec![R::zero(); i + 1];
            c[i] = R::neg(&self[i][i]);
            let mut mul = R::one();
            for j in (0..i).rev() {
                mul = R::mul(&mul, &self[j + 1][j]);
                c[j] = R::neg(&R::mul(&mul, &self[j][i]));
            }
            for k in (0..=i).rev() {
                let mut value = R::dot_product(&dp[k], &c[k..]);
                if k > 0 {
                    R::add_assign(&mut value, dp[k - 1].last().unwrap());
                }
                dp[k].push(value);
            }
            dp[i + 1].push(R::one());
        }
        dp.into_iter().map(|mut c| c.pop().unwrap()).collect()
    }

    /// Pfaffian of an alternating matrix. Only the strict upper triangle is read.
    pub fn pfaffian(&mut self) -> R::T {
        let n = self.shape.0;
        assert_eq!(n, self.shape.1);
        if !n.is_multiple_of(2) {
            return R::zero();
        }
        let mut pf = R::one();
        for i in (0..n).step_by(2) {
            let j = i + 1;
            let Some(p) = (j..n).find(|&k| !R::is_zero(&self[i][k])) else {
                return R::zero();
            };
            if p != j {
                pf = R::neg(&pf);
                self[i].swap(j, p);
                // Swapping indices reverses the edges between them in the upper triangle.
                let (left, right) = self.data.split_at_mut(p);
                let (row, middle) = left[j..].split_first_mut().unwrap();
                for (x, other) in row[j + 1..p].iter_mut().zip(middle) {
                    let y = R::neg(x);
                    *x = R::neg(&other[p]);
                    other[p] = y;
                }
                row[p] = R::neg(&row[p]);
                row[p + 1..].swap_with_slice(&mut right[0][p + 1..]);
            }
            let (upper, lower) = self.data.split_at_mut(j + 1);
            let (x, y) = (&upper[i], &upper[j]);
            R::mul_assign(&mut pf, &x[j]);
            let inv = R::inv(&x[j]);
            for (k, row) in (j + 1..n).zip(lower) {
                if !R::is_zero(&y[k]) {
                    R::add_scaled_assign(&mut row[k + 1..], &x[k + 1..], &R::mul(&y[k], &inv));
                }
                if !R::is_zero(&x[k]) {
                    let factor = R::neg(&R::mul(&x[k], &inv));
                    R::add_scaled_assign(&mut row[k + 1..], &y[k + 1..], &factor);
                }
            }
        }
        pf
    }
}

impl<R> Matrix<R>
where
    R: Ring<Additive: Invertible>,
{
    /// Sum over permutations of products in row order, in O(n 2^n) time for n < usize::BITS.
    pub fn permanent(&self) -> R::T {
        let n = self.shape.0;
        assert_eq!(self.shape.1, n);
        assert!(n < usize::BITS as usize);
        if n == 0 {
            return R::one();
        }
        let columns = self.transpose();
        let half = R::inverse_two();
        let mut sums = vec![R::zero(); n];
        // Centering at half the row totals makes complementary subsets equal
        // after the inclusion-exclusion sign, so one column can stay fixed.
        if let Some(inv) = &half {
            for (sum, row) in sums.iter_mut().zip(&self.data) {
                for x in row {
                    R::add_assign(sum, x);
                }
                *sum = R::neg(&R::mul(sum, inv));
            }
        }
        let mut result = R::zero();
        for mask in 0usize..1 << (n - usize::from(half.is_some())) {
            if mask != 0 {
                let j = mask.trailing_zeros() as usize;
                if mask >> j & 2 == 0 {
                    for (x, y) in sums.iter_mut().zip(&columns[j]) {
                        R::add_assign(x, y);
                    }
                } else {
                    for (x, y) in sums.iter_mut().zip(&columns[j]) {
                        R::sub_assign(x, y);
                    }
                }
            }
            let (blocks, rest) = sums.as_chunks();
            let mut product = R::one();
            for [a, b, c, d] in blocks {
                R::mul_assign(&mut product, &R::mul(&R::mul(a, b), &R::mul(c, d)));
            }
            for x in rest {
                R::mul_assign(&mut product, x);
            }
            if (mask ^ n) & 1 == 0 {
                R::add_assign(&mut result, &product);
            } else {
                R::sub_assign(&mut result, &product);
            }
        }
        if half.is_some() {
            R::add(&result, &result)
        } else {
            result
        }
    }
}

impl<R> Matrix<R>
where
    R: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
{
    fn inverse_by_blocks(&self) -> Option<Self> {
        let n = self.shape.0;
        let m = n / 2;
        let a = Self::new_with((m, m), |i, j| self[i][j].clone());
        if let Some(mut ai) = a.inverse() {
            let b = Self::new_with((m, n - m), |i, j| self[i][j + m].clone());
            let c = Self::new_with((n - m, m), |i, j| self[i + m][j].clone());
            let mut d = Self::new_with((n - m, n - m), |i, j| self[i + m][j + m].clone());
            let v = &c * &ai;
            d -= &v * &b;
            let di = d.inverse()?;
            let u = &ai * &b;
            let r = &u * &di;
            let t = &di * &v;
            ai += &r * &v;
            let mut inverse = Self::zeros((n, n));
            for i in 0..m {
                inverse[i][..m].clone_from_slice(&ai[i]);
                for (x, y) in inverse[i][m..].iter_mut().zip(&r[i]) {
                    *x = R::neg(y);
                }
            }
            for i in m..n {
                for (x, y) in inverse[i][..m].iter_mut().zip(&t[i - m]) {
                    *x = R::neg(y);
                }
                inverse[i][m..].clone_from_slice(&di[i - m]);
            }
            return Some(inverse);
        }
        self.inverse_by_elimination::<false>()
    }

    fn inverse_by_elimination<const ADJUGATE: bool>(&self) -> Option<Self> {
        let (mut inverse, det) = self.clone().gauss_jordan::<ADJUGATE>()?;
        if ADJUGATE && !R::is_zero(&det) {
            inverse *= &det;
        }
        Some(inverse)
    }

    // For an adjugate, return the unscaled inverse and determinant if regular,
    // or the adjugate itself and zero if singular.
    fn gauss_jordan<const ADJUGATE: bool>(self) -> Option<(Self, R::T)> {
        let n = self.shape.0;
        let mut a = self;
        let mut inverse = Self::eye((n, n));
        let mut ranges: Vec<_> = (0..n).map(|i| (i, i + 1)).collect();
        let mut det = R::one();
        let mut free = None;
        for col in 0..n {
            let r = col - usize::from(free.is_some());
            let Some(pivot) = (r..n).find(|&i| !R::is_zero(&a[i][col])) else {
                if !ADJUGATE {
                    return None;
                }
                if free.replace(col).is_some() {
                    return Some((Self::zeros(a.shape), R::zero()));
                }
                continue;
            };
            a.data.swap(r, pivot);
            inverse.data.swap(r, pivot);
            ranges.swap(r, pivot);
            if ADJUGATE {
                if pivot != r {
                    det = R::neg(&det);
                }
                R::mul_assign(&mut det, &a[r][col]);
            }
            let d = R::inv(&a[r][col]);
            for x in &mut a[r][col + 1..] {
                R::mul_assign(x, &d);
            }
            let (left, right) = ranges[r];
            for x in &mut inverse[r][left..right] {
                R::mul_assign(x, &d);
            }

            let (a_upper, a_lower) = a.data.split_at_mut(r + 1);
            let pivot_a = &a_upper[r];
            let (inverse_upper, inverse_lower) = inverse.data.split_at_mut(r + 1);
            let pivot_inverse = &inverse_upper[r];
            let (ranges_upper, ranges_lower) = ranges.split_at_mut(r + 1);
            let (left, right) = ranges_upper[r];
            for ((a, inverse), range) in a_lower.iter_mut().zip(inverse_lower).zip(ranges_lower) {
                if R::is_zero(&a[col]) {
                    continue;
                }
                let e = R::neg(&a[col]);
                R::add_scaled_assign(&mut a[col + 1..], &pivot_a[col + 1..], &e);
                R::add_scaled_assign(&mut inverse[left..right], &pivot_inverse[left..right], &e);
                range.0 = range.0.min(left);
                range.1 = range.1.max(right);
            }
        }
        if let Some(f) = free {
            // The last transformation row spans the left kernel. Moving the free
            // column to the end gives the sign of the complementary minor.
            let mut x = vec![R::zero(); n];
            x[f] = if (n - 1 - f).is_multiple_of(2) {
                det
            } else {
                R::neg(&det)
            };
            for i in (0..f).rev() {
                x[i] = R::neg(&R::dot_product(&a[i][i + 1..=f], &x[i + 1..=f]));
            }
            let adjugate = Self::new_with(a.shape, |i, j| R::mul(&x[i], &inverse[n - 1][j]));
            return Some((adjugate, R::zero()));
        }
        for r in (0..n).rev() {
            let (left, right) = ranges[r];
            let (inverse_upper, inverse_lower) = inverse.data.split_at_mut(r);
            let pivot_inverse = &inverse_lower[0];
            let (ranges_upper, _) = ranges.split_at_mut(r);
            for ((a, inverse), range) in a.data[..r].iter_mut().zip(inverse_upper).zip(ranges_upper)
            {
                if R::is_zero(&a[r]) {
                    continue;
                }
                let e = &a[r];
                R::add_scaled_assign(
                    &mut inverse[left..right],
                    &pivot_inverse[left..right],
                    &R::neg(e),
                );
                range.0 = range.0.min(left);
                range.1 = range.1.max(right);
            }
        }
        Some((inverse, det))
    }
}

impl<R> Index<usize> for Matrix<R>
where
    R: SemiRing,
{
    type Output = Vec<R::T>;
    fn index(&self, index: usize) -> &Self::Output {
        &self.data[index]
    }
}

impl<R> IndexMut<usize> for Matrix<R>
where
    R: SemiRing,
{
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.data[index]
    }
}

impl<R, D> Index<(usize, usize)> for Matrix<R, D>
where
    R: SemiRing,
    D: MatrixData<R::T>,
{
    type Output = R::T;
    fn index(&self, index: (usize, usize)) -> &Self::Output {
        &self.data.row(index.0, self.shape.1)[index.1]
    }
}

impl<R, D> IndexMut<(usize, usize)> for Matrix<R, D>
where
    R: SemiRing,
    D: MatrixData<R::T>,
{
    fn index_mut(&mut self, index: (usize, usize)) -> &mut Self::Output {
        &mut self.data.row_mut(index.0, self.shape.1)[index.1]
    }
}

macro_rules! impl_matrix_pairwise_binop {
    ($imp:ident, $method:ident, $imp_assign:ident, $method_assign:ident $(where [$($clauses:tt)*])?) => {
        impl<R> $imp_assign for Matrix<R>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            fn $method_assign(&mut self, rhs: Self) {
                self.pairwise_assign(&rhs, |a, b| R::$method_assign(a, b));
            }
        }
        impl<R> $imp_assign<&Matrix<R>> for Matrix<R>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            fn $method_assign(&mut self, rhs: &Self) {
                self.pairwise_assign(rhs, |a, b| R::$method_assign(a, b));
            }
        }
        impl<R> $imp for Matrix<R>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            type Output = Matrix<R>;
            fn $method(mut self, rhs: Self) -> Self::Output {
                self.$method_assign(rhs);
                self
            }
        }
        impl<R> $imp<&Matrix<R>> for Matrix<R>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            type Output = Matrix<R>;
            fn $method(mut self, rhs: &Self) -> Self::Output {
                self.$method_assign(rhs);
                self
            }
        }
        impl<R> $imp<Matrix<R>> for &Matrix<R>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            type Output = Matrix<R>;
            fn $method(self, mut rhs: Matrix<R>) -> Self::Output {
                rhs.pairwise_assign(self, |a, b| *a = R::$method(b, a));
                rhs
            }
        }
        impl<R> $imp<&Matrix<R>> for &Matrix<R>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            type Output = Matrix<R>;
            fn $method(self, rhs: &Matrix<R>) -> Self::Output {
                let mut this = self.clone();
                this.$method_assign(rhs);
                this
            }
        }
    };
}

impl_matrix_pairwise_binop!(Add, add, AddAssign, add_assign);
impl_matrix_pairwise_binop!(Sub, sub, SubAssign, sub_assign where [R: SemiRing<Additive: Invertible>]);

impl<R, D> Mul for Matrix<R, D>
where
    R: SemiRing,
    D: MatrixData<R::T>,
{
    type Output = Matrix<R, D>;
    fn mul(self, rhs: Self) -> Self::Output {
        Self::product(Cow::Owned(self), &rhs)
    }
}
impl<R, D> Mul<&Matrix<R, D>> for Matrix<R, D>
where
    R: SemiRing,
    D: MatrixData<R::T>,
{
    type Output = Matrix<R, D>;
    fn mul(self, rhs: &Matrix<R, D>) -> Self::Output {
        Self::product(Cow::Owned(self), rhs)
    }
}
impl<R, D> Mul<Matrix<R, D>> for &Matrix<R, D>
where
    R: SemiRing,
    D: MatrixData<R::T>,
{
    type Output = Matrix<R, D>;
    fn mul(self, rhs: Matrix<R, D>) -> Self::Output {
        self.mul(&rhs)
    }
}
impl<R, D> Mul<&Matrix<R, D>> for &Matrix<R, D>
where
    R: SemiRing,
    D: MatrixData<R::T>,
{
    type Output = Matrix<R, D>;
    fn mul(self, rhs: &Matrix<R, D>) -> Self::Output {
        Matrix::product(Cow::Borrowed(self), rhs)
    }
}

impl<R, D> Matrix<R, D>
where
    R: SemiRing,
{
    #[inline]
    fn product(lhs: Cow<'_, Self>, rhs: &Self) -> Self
    where
        D: MatrixData<R::T>,
    {
        assert_eq!(lhs.shape.1, rhs.shape.0);
        #[cfg(target_arch = "x86_64")]
        if lhs.shape.0.min(lhs.shape.1).min(rhs.shape.1) >= 9
            && let Some(kernel) = simd::Kernel::new::<R>()
        {
            // SAFETY: Kernel::new checked AVX2.
            return unsafe { kernel.product(lhs, rhs) };
        }
        let m = lhs.shape.1;
        let p = rhs.shape.1;
        // For short inner products (m <= 128), row updates win from 32 columns on.
        let row_threshold = if m <= 128 { m.min(32) } else { m };
        let min_simd_width = match R::MIN_ROW_WIDTH {
            Some((width, simd)) if p >= width.min(row_threshold) => simd,
            _ => return lhs.mul_via_dot_products(rhs),
        };
        if p < min_simd_width {
            return lhs.mul_via_rows(rhs);
        }
        crate::avx_helper!(@versions avx512, avx2;
            <R, D>(lhs: &Matrix<R, D>, rhs: &Matrix<R, D>) -> Matrix<R, D>
            where R: SemiRing, D: MatrixData<R::T> {
                lhs.mul_via_rows(rhs)
            }
        );
        // SAFETY: the dispatcher checks all features used by the selected version.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { avx512(&lhs, rhs) }, unsafe { avx2(&lhs, rhs) }, lhs.mul_via_rows(rhs)
        )
    }

    #[inline(always)]
    fn mul_via_rows(&self, rhs: &Self) -> Self
    where
        D: MatrixData<R::T>,
    {
        let (n, m) = self.shape;
        let p = rhs.shape.1;
        let mut data = D::from_rows((n, p), (0..n).map(|_| std::iter::repeat_n(R::zero(), p)));
        for i in 0..n {
            let out = data.row_mut(i, p);
            for (k, a) in self.data.row(i, m).iter().enumerate() {
                R::add_scaled_assign(out, rhs.data.row(k, p), a);
            }
        }
        Self {
            shape: (n, p),
            data,
            _marker: PhantomData,
        }
    }

    fn mul_via_dot_products(&self, rhs: &Self) -> Self
    where
        D: MatrixData<R::T>,
    {
        let (n, m) = self.shape;
        let p = rhs.shape.1;
        let rhs: Box<[R::T]> = MatrixData::from_rows(
            (p, m),
            (0..p).map(|i| (0..m).map(move |j| rhs.data.row(j, p)[i].clone())),
        );
        let data = if m == 0 {
            D::from_rows((n, p), (0..n).map(|_| std::iter::repeat_n(R::zero(), p)))
        } else {
            D::from_rows(
                (n, p),
                (0..n).map(|i| {
                    let row = self.data.row(i, m);
                    rhs.chunks_exact(m).map(move |col| R::dot_product(row, col))
                }),
            )
        };
        Matrix {
            shape: (n, p),
            data,
            _marker: PhantomData,
        }
    }
}

fn strassen_rec<R: Ring>(
    a: &[R::T],
    b: &[R::T],
    c: &mut [R::T],
    shape: (usize, usize, usize),
    stride_a: usize,
    stride_b: usize,
) {
    let (n, m, p) = shape;
    fn add_block<R: Ring>(
        a: &[R::T],
        b: &[R::T],
        out: &mut [R::T],
        n: usize,
        stride_a: usize,
        stride_b: usize,
    ) {
        for ((a, b), c) in a
            .chunks(stride_a)
            .zip(b.chunks(stride_b))
            .zip(out.chunks_exact_mut(n))
        {
            for ((a, b), c) in a.iter().zip(b.iter()).zip(c.iter_mut()) {
                *c = R::add(a, b);
            }
        }
    }

    fn sub_block<R: Ring>(
        a: &[R::T],
        b: &[R::T],
        out: &mut [R::T],
        n: usize,
        stride_a: usize,
        stride_b: usize,
    ) {
        for ((a, b), c) in a
            .chunks(stride_a)
            .zip(b.chunks(stride_b))
            .zip(out.chunks_exact_mut(n))
        {
            for ((a, b), c) in a.iter().zip(b.iter()).zip(c.iter_mut()) {
                *c = R::sub(a, b);
            }
        }
    }

    if n.min(m).min(p) <= 128 {
        let transposed: Vec<_> = (0..p)
            .flat_map(|j| (0..m).map(move |i| b[i * stride_b + j].clone()))
            .collect();
        for (a, c) in a.chunks(stride_a).zip(c.chunks_exact_mut(p)) {
            for (b, c) in transposed.chunks_exact(m).zip(c) {
                *c = R::dot_product(&a[..m], b);
            }
        }
        return;
    }
    let (h, k, w) = (n / 2, m / 2, p / 2);
    let a11 = 0;
    let a12 = k;
    let a21 = h * stride_a;
    let a22 = a21 + k;
    let b11 = 0;
    let b12 = w;
    let b21 = k * stride_b;
    let b22 = b21 + w;

    let block = h * w;
    let mut buf = vec![R::zero(); h * k + k * w + block * 7];
    let (s1, rest) = buf.split_at_mut(h * k);
    let (s2, m_buf) = rest.split_at_mut(k * w);
    let (m1, rest) = m_buf.split_at_mut(block);
    let (m2, rest) = rest.split_at_mut(block);
    let (m3, rest) = rest.split_at_mut(block);
    let (m4, rest) = rest.split_at_mut(block);
    let (m5, rest) = rest.split_at_mut(block);
    let (m6, m7) = rest.split_at_mut(block);

    // (A11 + A22)(B11 + B22)
    add_block::<R>(&a[a11..], &a[a22..], s1, k, stride_a, stride_a);
    add_block::<R>(&b[b11..], &b[b22..], s2, w, stride_b, stride_b);
    strassen_rec::<R>(s1, s2, m1, (h, k, w), k, w);

    // (A21 + A22) B11
    add_block::<R>(&a[a21..], &a[a22..], s1, k, stride_a, stride_a);
    strassen_rec::<R>(s1, &b[b11..], m2, (h, k, w), k, stride_b);

    // A11 (B12 - B22)
    sub_block::<R>(&b[b12..], &b[b22..], s2, w, stride_b, stride_b);
    strassen_rec::<R>(&a[a11..], s2, m3, (h, k, w), stride_a, w);

    // A22 (B21 - B11)
    sub_block::<R>(&b[b21..], &b[b11..], s2, w, stride_b, stride_b);
    strassen_rec::<R>(&a[a22..], s2, m4, (h, k, w), stride_a, w);

    // (A11 + A12) B22
    add_block::<R>(&a[a11..], &a[a12..], s1, k, stride_a, stride_a);
    strassen_rec::<R>(s1, &b[b22..], m5, (h, k, w), k, stride_b);

    // (A21 - A11)(B11 + B12)
    sub_block::<R>(&a[a21..], &a[a11..], s1, k, stride_a, stride_a);
    add_block::<R>(&b[b11..], &b[b12..], s2, w, stride_b, stride_b);
    strassen_rec::<R>(s1, s2, m6, (h, k, w), k, w);

    // (A12 - A22)(B21 + B22)
    sub_block::<R>(&a[a12..], &a[a22..], s1, k, stride_a, stride_a);
    add_block::<R>(&b[b21..], &b[b22..], s2, w, stride_b, stride_b);
    strassen_rec::<R>(s1, s2, m7, (h, k, w), k, w);

    let c11 = 0;
    let c12 = w;
    let c21 = h * p;
    let c22 = c21 + w;
    for ((((m1, m4), m5), m7), c) in m1
        .iter()
        .zip(m4.iter())
        .zip(m5.iter())
        .zip(m7.iter())
        .zip(c[c11..].chunks_mut(p).flat_map(|c| c.iter_mut().take(w)))
    {
        *c = R::add(m1, m4);
        R::sub_assign(c, m5);
        R::add_assign(c, m7);
    }
    for ((m3, m5), c) in m3
        .iter()
        .zip(m5.iter())
        .zip(c[c12..].chunks_mut(p).flat_map(|c| c.iter_mut().take(w)))
    {
        *c = R::add(m3, m5);
    }
    for ((m2, m4), c) in m2
        .iter()
        .zip(m4.iter())
        .zip(c[c21..].chunks_mut(p).flat_map(|c| c.iter_mut().take(w)))
    {
        *c = R::add(m2, m4);
    }
    for ((((m1, m2), m3), m6), c) in m1
        .iter()
        .zip(m2.iter())
        .zip(m3.iter())
        .zip(m6.iter())
        .zip(c[c22..].chunks_mut(p).flat_map(|c| c.iter_mut().take(w)))
    {
        *c = R::sub(m1, m2);
        R::add_assign(c, m3);
        R::add_assign(c, m6);
    }
}

impl<R> Matrix<R>
where
    R: Ring,
{
    /// Uses the same SIMD product as `*` when available. Otherwise uses Strassen
    /// for dimensions above 256, trading extra space for fewer ring multiplications.
    pub fn mul_strassen(&self, rhs: &Matrix<R>) -> Matrix<R> {
        assert_eq!(self.shape.1, rhs.shape.0);
        let (n, m) = self.shape;
        let p = rhs.shape.1;
        if n == 0 || m == 0 || p == 0 {
            return Matrix::zeros((n, p));
        }
        let split = n.min(m).min(p).div_ceil(128).next_power_of_two();
        if split <= 2 {
            return self * rhs;
        }
        #[cfg(target_arch = "x86_64")]
        if let Some(kernel) = simd::Kernel::new::<R>() {
            // SAFETY: Kernel::new checked AVX2.
            return unsafe { kernel.product(Cow::Borrowed(self), rhs) };
        }
        let rows = n.div_ceil(split) * split;
        let inner = m.div_ceil(split) * split;
        let cols = p.div_ceil(split) * split;
        let mut a = vec![R::zero(); rows * inner];
        for (a, data) in a.chunks_exact_mut(inner).zip(&self.data) {
            a[..m].clone_from_slice(data);
        }
        let mut b = vec![R::zero(); inner * cols];
        for (b, data) in b.chunks_exact_mut(cols).zip(&rhs.data) {
            b[..p].clone_from_slice(data);
        }
        let mut c = vec![R::zero(); rows * cols];
        strassen_rec::<R>(&a, &b, &mut c, (rows, inner, cols), inner, cols);
        let mut res = Matrix::zeros((n, p));
        for (data, c) in res.data.iter_mut().zip(c.chunks_exact(cols)) {
            data.clone_from_slice(&c[..p]);
        }
        res
    }
}

impl<R> MulAssign<&R::T> for Matrix<R>
where
    R: SemiRing,
{
    fn mul_assign(&mut self, rhs: &R::T) {
        for i in 0..self.shape.0 {
            for j in 0..self.shape.1 {
                R::mul_assign(&mut self[(i, j)], rhs);
            }
        }
    }
}

impl<R> Neg for Matrix<R>
where
    R: SemiRing<Additive: Invertible>,
{
    type Output = Self;

    fn neg(self) -> Self::Output {
        self.map(|x| R::neg(x))
    }
}

impl<R> Neg for &Matrix<R>
where
    R: SemiRing<Additive: Invertible>,
{
    type Output = Matrix<R>;

    fn neg(self) -> Self::Output {
        self.map(|x| R::neg(x))
    }
}

impl<R> Matrix<R>
where
    R: SemiRing,
{
    pub fn pow(self, mut n: usize) -> Self {
        assert_eq!(self.shape.0, self.shape.1);
        let mut res = Matrix::eye(self.shape);
        let mut x = self;
        while n > 0 {
            if n & 1 == 1 {
                res = &res * &x;
            }
            n >>= 1;
            if n != 0 {
                x = &x * &x;
            }
        }
        res
    }
}

impl<R> Matrix<R>
where
    R: Ring,
{
    /// Binary exponentiation with `mul_strassen`, with the same trade-off versus `pow`.
    pub fn pow_strassen(self, mut n: usize) -> Self {
        assert_eq!(self.shape.0, self.shape.1);
        let mut res = Matrix::eye(self.shape);
        let mut x = self;
        while n > 0 {
            if n & 1 == 1 {
                res = res.mul_strassen(&x);
            }
            n >>= 1;
            if n != 0 {
                x = x.mul_strassen(&x);
            }
        }
        res
    }
}

trait MatrixData<T>: Clone {
    fn from_rows<I>(shape: (usize, usize), rows: impl Iterator<Item = I>) -> Self
    where
        I: Iterator<Item = T>;
    fn row(&self, i: usize, width: usize) -> &[T];
    fn row_mut(&mut self, i: usize, width: usize) -> &mut [T];
}

impl<T> MatrixData<T> for Vec<Vec<T>>
where
    T: Clone,
{
    fn from_rows<I>(_: (usize, usize), rows: impl Iterator<Item = I>) -> Self
    where
        I: Iterator<Item = T>,
    {
        rows.map(Iterator::collect).collect()
    }

    fn row(&self, i: usize, _: usize) -> &[T] {
        &self[i]
    }

    fn row_mut(&mut self, i: usize, _: usize) -> &mut [T] {
        &mut self[i]
    }
}

impl<T> MatrixData<T> for Box<[T]>
where
    T: Clone,
{
    fn from_rows<I>(shape: (usize, usize), rows: impl Iterator<Item = I>) -> Self
    where
        I: Iterator<Item = T>,
    {
        let mut data = Vec::with_capacity(shape.0 * shape.1);
        for row in rows {
            data.extend(row);
        }
        data.into_boxed_slice()
    }

    fn row(&self, i: usize, width: usize) -> &[T] {
        &self[i * width..(i + 1) * width]
    }

    fn row_mut(&mut self, i: usize, width: usize) -> &mut [T] {
        &mut self[i * width..(i + 1) * width]
    }
}

#[cfg(target_arch = "x86_64")]
mod simd;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AddMulOperation, MaxPlus, MinPlus},
        algorithm::SliceCombinationsExt,
        num::{One, Zero, mint_basic::DynMIntU32, montgomery::MInt998244353 as Mont},
        rand, rand_value,
        tools::{
            Xorshift,
            testutil::{Triangular, integer_cases, sequence_cases},
        },
    };

    type R = AddMulOperation<DynMIntU32>;

    fn random_matrix(rng: &mut Xorshift, shape: (usize, usize)) -> Matrix<R> {
        if rng.gen_bool(0.5) {
            Matrix::new_with(shape, |_, _| rng.random(..))
        } else if rng.gen_bool(0.5) {
            let r = rng.randf();
            Matrix::new_with(shape, |_, _| {
                if rng.gen_bool(r) {
                    rng.random(..)
                } else {
                    DynMIntU32::zero()
                }
            })
        } else if rng.gen_bool(0.5) {
            let mut mat = Matrix::new_with(shape, |_, _| rng.random(..));
            let i0 = rng.random(0..shape.0);
            let i1 = rng.random(0..shape.0);
            let x: DynMIntU32 = rng.random(..);
            for j in 0..shape.1 {
                mat[(i0, j)] = mat[(i1, j)] * x;
            }
            mat
        } else {
            let mut rows: Vec<_> = (0..shape.0).collect();
            let mut cols: Vec<_> = (0..shape.1).collect();
            rng.shuffle(&mut rows);
            rng.shuffle(&mut cols);
            let mut mat = Matrix::zeros(shape);
            for (&i, &j) in rows.iter().zip(&cols) {
                mat[i][j] = DynMIntU32::one();
            }
            mat
        }
    }

    #[test]
    fn test_pow() {
        for x in integer_cases(i64::MIN..=i64::MAX) {
            for exponent in 0..=i64::BITS {
                if let Some(expected) = x.checked_pow(exponent) {
                    let matrix = Matrix::<AddMulOperation<i64>>::from_vec(vec![vec![x]]);
                    let expected = Matrix::from_vec(vec![vec![expected]]);
                    assert_eq!(matrix.clone().pow(exponent as usize), expected);
                    assert_eq!(matrix.pow_strassen(exponent as usize), expected);
                }
            }
        }
        DynMIntU32::set_mod(998_244_353);
        let mut rng = Xorshift::default();
        for n in 0..=8 {
            for values in sequence_cases(&mut rng, 0..=998_244_352u32, n * n..=n * n) {
                let matrix =
                    Matrix::<R>::new_with((n, n), |i, j| DynMIntU32::from(values[i * n + j]));
                let mut expected: Vec<Vec<_>> = (0..n)
                    .map(|i| (0..n).map(|j| DynMIntU32::from((i == j) as u32)).collect())
                    .collect();
                for exponent in 0..=n + 2 {
                    if exponent != 0 {
                        expected = (0..n)
                            .map(|i| {
                                (0..n)
                                    .map(|j| (0..n).map(|k| expected[i][k] * matrix[k][j]).sum())
                                    .collect()
                            })
                            .collect();
                    }
                    let expected_matrix = Matrix::from_vec(expected.clone());
                    assert_eq!(matrix.clone().pow(exponent), expected_matrix);
                    assert_eq!(matrix.clone().pow_strassen(exponent), expected_matrix);
                }
            }
        }
    }

    #[test]
    fn test_eye() {
        for (n, m) in (0..=32).flat_map(|n| (0..=32).map(move |m| (n, m))) {
            let result = Matrix::<R>::eye((n, m));
            let expected = Matrix::<R>::new_with((n, m), |i, j| DynMIntU32::from((i == j) as u32));
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn test_add() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30, m: 1..30);
            let a = Matrix::<R>::new_with((n, m), |_, _| rng.random(..));
            let b = Matrix::<R>::new_with((n, m), |_, _| rng.random(..));
            assert_eq!(&a + &b, a.clone() + b.clone());
            assert_eq!(a.clone() + &b, a.clone() + b.clone());
            assert_eq!(&a + b.clone(), a.clone() + b.clone());
        }
    }

    #[test]
    fn test_sub() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30, m: 1..30);
            let a = Matrix::<R>::new_with((n, m), |_, _| rng.random(..));
            let b = Matrix::<R>::new_with((n, m), |_, _| rng.random(..));
            assert_eq!(&a - &b, a.clone() - b.clone());
            assert_eq!(a.clone() - &b, a.clone() - b.clone());
            assert_eq!(&a - b.clone(), a.clone() - b.clone());
        }
    }

    #[test]
    fn test_mul() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30, m: 1..30, l: 1..30);
            let a = Matrix::<R>::new_with((n, m), |_, _| rng.random(..));
            let b = Matrix::<R>::new_with((m, l), |_, _| rng.random(..));
            assert_eq!(&a * &b, a.clone() * b.clone());
            assert_eq!(a.clone() * &b, a.clone() * b.clone());
            assert_eq!(&a * b.clone(), a.clone() * b.clone());
            assert_eq!(
                &a * &b,
                Matrix::new_with((n, l), |i, j| (0..m).map(|k| a[i][k] * b[k][j]).sum())
            );
            let c = rng.random(..);
            let mut ac = a.clone();
            ac *= &c;
            assert_eq!(ac, Matrix::new_with(a.shape, |i, j| a[i][j] * c));
        }
        for _ in 0..12 {
            rand!(rng, n: 257..520, m: 257..520, l: 257..520);
            let a = Matrix::<R>::new_with((n, m), |_, _| rng.random(..));
            let b = Matrix::<R>::new_with((m, l), |_, _| rng.random(..));
            let bt = b.transpose();
            let expected = Matrix::new_with((n, l), |i, j| R::dot_product(&a[i], &bt[j]));
            assert_eq!(&a * &b, expected);
            assert_eq!(a.mul_strassen(&b), expected);
        }
    }

    #[test]
    fn test_row_reduction() {
        const Q: usize = 1000;
        let mut rng = Xorshift::default();
        let ps = [2, 3, 1_000_000_007];
        for iteration in 0..Q {
            let m = ps[rng.random(..ps.len())];
            DynMIntU32::set_mod(m);
            let n = if iteration < 12 {
                rng.random(128..260)
            } else {
                rng.random(2..=30)
            };
            let mat = Matrix::<R>::new_with((n, n), |_, _| rng.random(..));
            let rank = mat.clone().rank();
            let inv = mat.inverse();
            assert_eq!(rank == n, inv.is_some());
            if let Some(inv) = inv {
                assert_eq!(&mat * &inv, Matrix::eye((n, n)));
            }
        }
        for _ in 0..100 {
            let m = ps[rng.random(..ps.len())];
            DynMIntU32::set_mod(m);
            let shape = (rng.random(1..=30), rng.random(1..=30));
            let mat = random_matrix(&mut rng, shape);
            let mut reduced = mat.clone();
            reduced.row_reduction(false);
            let expected = reduced
                .data
                .iter()
                .filter(|row| row.iter().any(|x| !R::is_zero(x)))
                .count();
            assert_eq!(mat.clone().rank(), expected);
        }
    }

    #[test]
    fn test_determinant() {
        let mut rng = Xorshift::new_with_seed(358224);
        let ps = [2, 3, 1_000_000_007];
        for iteration in 0..300 {
            DynMIntU32::set_mod(ps[rng.random(..ps.len())]);
            let n = if iteration < 24 {
                rng.random(128..260)
            } else {
                rng.random(0..32)
            };
            let mut mat = Matrix::<R>::new_with((n, n), |i, j| {
                if i <= j {
                    rng.random(..)
                } else {
                    DynMIntU32::zero()
                }
            });
            if n != 0 && rng.gen_bool(0.5) {
                let col = rng.random(..n);
                for row in &mut mat.data {
                    row[col] = DynMIntU32::zero();
                }
            }
            let mut expected: DynMIntU32 = (0..n).map(|i| mat[i][i]).product();
            for _ in 0..3 * n {
                let i = rng.random(..n);
                let j = rng.random(..n);
                if i == j {
                    continue;
                }
                if rng.gen_bool(0.5) {
                    mat.data.swap(i, j);
                    expected = -expected;
                } else {
                    let factor: DynMIntU32 = rng.random(..);
                    for k in 0..n {
                        let x = mat[j][k] * factor;
                        mat[i][k] += x;
                    }
                }
            }
            let mut reduced = mat.clone();
            reduced.row_reduction(false);
            let rank = reduced
                .data
                .iter()
                .filter(|row| row.iter().any(|x| !R::is_zero(x)))
                .count();
            assert_eq!(mat.determinant(), expected);
            assert_eq!(mat.rank(), rank);
        }
    }

    #[test]
    fn test_system_of_linear_equations() {
        let mut rng = Xorshift::new_with_seed(746182);
        let ps = [2, 3, 1_000_000_007];
        for iteration in 0..300 {
            DynMIntU32::set_mod(ps[rng.random(..ps.len())]);
            let (n, m): (usize, usize) = if iteration < 24 {
                (rng.random(96..200), rng.random(96..200))
            } else {
                (rng.random(0..32), rng.random(0..32))
            };
            let r = rng.random(0..=n.min(m));
            let mut a = &Matrix::<R>::new_with((n, r), |_, _| rng.random(..))
                * &Matrix::new_with((r, m), |_, _| rng.random(..));
            for j in 0..m {
                if rng.gen_bool(0.1) {
                    for row in &mut a.data {
                        row[j] = DynMIntU32::zero();
                    }
                }
            }
            let b: Vec<DynMIntU32> = if rng.gen_bool(0.5) {
                let x: Vec<DynMIntU32> = rand_value!(rng, [..; m]);
                a.data.iter().map(|row| R::dot_product(row, &x)).collect()
            } else {
                rand_value!(rng, [..; n])
            };
            let mut reduced = a.clone();
            reduced.add_col_with(|i, _| b[i]);
            reduced.row_reduction(true);
            let rank = reduced
                .data
                .iter()
                .filter(|row| row[..m].iter().any(|x| !x.is_zero()))
                .count();
            let solvable = reduced
                .data
                .iter()
                .all(|row| row[m].is_zero() || row[..m].iter().any(|x| !x.is_zero()));
            let solution = a.solve_system_of_linear_equations(&b);
            assert_eq!(solution.is_some(), solvable);
            if let Some(sol) = solution {
                assert_eq!(sol.basis.len(), m - rank);
                for (row, expected) in a.data.iter().zip(&b) {
                    assert_eq!(R::dot_product(row, &sol.particular), *expected);
                    for vector in &sol.basis {
                        assert!(R::dot_product(row, vector).is_zero());
                    }
                }
                let mut basis = Matrix::<R>::from_vec(sol.basis);
                basis.row_reduction(true);
                assert_eq!(
                    basis
                        .data
                        .iter()
                        .filter(|row| row.iter().any(|x| !x.is_zero()))
                        .count(),
                    m - rank
                );
            }
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_adjugate() {
        let mut rng = Xorshift::default();
        for p in [2, 3, 998_244_353] {
            DynMIntU32::set_mod(p);
            for n in 0usize..=10 {
                for rank in 0..=n {
                    let mut a = Matrix::<R>::eye((n, n));
                    for i in rank..n {
                        a[i][i] = R::zero();
                    }
                    for _ in 0..4 * n {
                        let i = rng.random(..n);
                        let j = rng.random(..n);
                        a.data.swap(i, j);
                        if i != j {
                            let c: DynMIntU32 = rng.random(..);
                            for k in 0..n {
                                a[i][k] = a[i][k] + c * a[j][k];
                            }
                            for k in 0..n {
                                a[k][j] = a[k][j] + c * a[k][i];
                            }
                        }
                    }
                    let expected = Matrix::new_with((n, n), |i, j| {
                        let mut minor = Matrix::<R>::new_with((n - 1, n - 1), |r, c| {
                            a[r + usize::from(r >= j)][c + usize::from(c >= i)]
                        });
                        let d = minor.determinant();
                        if (i + j) % 2 == 0 { d } else { -d }
                    });
                    assert_eq!(a.adjugate(), expected);
                }
            }
        }
        for (n, shift) in [(96, 2), (96, 3), (185, 2), (355, 2)] {
            let mut a =
                Matrix::<R>::new_with((n, n), |i, j| if i <= j { R::one() } else { R::zero() });
            a.data.rotate_left(shift);
            let signed = if shift * (n - 1) % 2 == 0 {
                R::one()
            } else {
                -R::one()
            };
            let adj = Matrix::<R>::new_with((n, n), |i, j| {
                let col = (j + shift) % n;
                if col == i {
                    signed
                } else if col == i + 1 {
                    -signed
                } else {
                    R::zero()
                }
            });
            assert_eq!(a.adjugate(), adj);
            // The largest size only checks padding blocks without any row of the matrix.
            if n == 355 {
                continue;
            }
            for c in [n / 3, n - 1] {
                let mut a = a.clone();
                for copy in [false, true] {
                    for row in &mut a.data {
                        row[c] = if copy { row[0] } else { R::zero() };
                    }
                    let mut expected = Matrix::<R>::zeros((n, n));
                    expected[c].copy_from_slice(&adj[c]);
                    if copy {
                        for (x, &y) in expected[0].iter_mut().zip(&adj[c]) {
                            *x = -y;
                        }
                    }
                    assert_eq!(a.adjugate(), expected);
                }
                let d = if c == n - 1 { n - 2 } else { n - 1 };
                for row in &mut a.data {
                    row[d] = row[0];
                }
                assert_eq!(a.adjugate(), Matrix::zeros((n, n)));
            }
            for row in &mut a.data {
                row[1] = R::zero();
                row[2] = R::zero();
            }
            assert_eq!(a.adjugate(), Matrix::zeros((n, n)));
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_pfaffian() {
        let mut rng = Xorshift::default();
        for p in [2, 3, 998_244_353] {
            DynMIntU32::set_mod(p);
            for n in 0..=16 {
                for sparse in [false, true] {
                    let mut a = Matrix::<R>::zeros((n, n));
                    for i in 0..n {
                        for j in i + 1..n {
                            if !sparse || rng.gen_bool(0.25) {
                                a[i][j] = rng.random(..);
                                a[j][i] = -a[i][j];
                            }
                        }
                    }
                    let mut dp = vec![R::zero(); 1 << n];
                    dp[0] = R::one();
                    for mask in 1usize..1 << n {
                        let i = mask.trailing_zeros() as usize;
                        let rest = mask & (mask - 1);
                        let mut sum = R::zero();
                        for j in (i + 1..n).rev() {
                            if rest >> j & 1 != 0 {
                                sum = a[i][j] * dp[rest ^ (1 << j)] - sum;
                            }
                        }
                        dp[mask] = sum;
                    }
                    assert_eq!(a.pfaffian(), dp[(1 << n) - 1]);
                }
            }
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_inverse_blocks() {
        for n in [63, 64, 65, 95, 97, 127, 129, 192] {
            let mut a =
                Matrix::<AddMulOperation<Mont>>::new_with((n, n), |i, j| -Mont::from(i.min(j) + 1));
            let mut inverse =
                Matrix::<AddMulOperation<Mont>>::new_with((n, n), |i, j| match i.abs_diff(j) {
                    0 => -Mont::from(1 + usize::from(i != n - 1)),
                    1 => Mont::one(),
                    _ => Mont::zero(),
                });
            assert_eq!(a.inverse().unwrap(), inverse);
            // The first swap makes the leading quarter singular, the second one the leading half.
            for (i, j) in [(n / 5, 2 * n / 5), (3 * n / 8, n - 1)] {
                a.data.swap(i, j);
                inverse.data.iter_mut().for_each(|row| row.swap(i, j));
                assert_eq!(a.inverse().unwrap(), inverse);
            }
            let adjugate = if n % 2 == 0 { inverse } else { -inverse };
            assert_eq!(a.adjugate(), adjugate);
            let mut missing = a.clone();
            for row in &mut missing.data {
                row[n / 3] = Mont::zero();
            }
            let mut expected = Matrix::zeros((n, n));
            expected[n / 3] = adjugate[n / 3].clone();
            assert_eq!(missing.adjugate(), expected);
            let mut singular = a.clone();
            singular.data[n - 1] = singular[0].clone();
            assert!(singular.inverse().is_none());
            let triangular = Matrix::<AddMulOperation<Mont>>::new_with((n, n), |i, j| {
                Mont::from(usize::from(i + j >= n - 1))
            });
            let expected = Matrix::new_with((n, n), |i, j| match i + j {
                x if x == n - 1 => Mont::one(),
                x if x == n - 2 => -Mont::one(),
                _ => Mont::zero(),
            });
            assert_eq!(triangular.inverse().unwrap(), expected);
            let mut reversed = Matrix::<AddMulOperation<Mont>>::eye((n, n));
            reversed.data.reverse();
            assert_eq!(reversed.inverse().unwrap(), reversed);
            assert_eq!(
                reversed.adjugate(),
                if n % 4 < 2 { reversed } else { -reversed }
            );
        }
    }

    #[test]
    fn test_flat_product() {
        let mut rng = Xorshift::default();
        for (n, m, k) in [
            (0, 3, 5),
            (7, 0, 4),
            (8, 3, 0),
            (8, 9, 10),
            (9, 9, 9),
            (32, 33, 65),
            (61, 63, 64),
            (65, 127, 129),
            (127, 128, 128),
        ] {
            for p in [3, 641, 998_244_353, (1 << 30) - 1, (1 << 30) + 1, u32::MAX] {
                DynMIntU32::set_mod(p);
                // The SIMD product multiplies the left entries by 2^32 before centering.
                let r = DynMIntU32::from(1u64 << 32).inv();
                let mut entry = |i| {
                    DynMIntU32::new(match i {
                        0 => p / 2,
                        1 => p / 2 + 1,
                        2 => p - 1,
                        _ => rng.random(..p),
                    })
                };
                // The offsets carry sums and differences of 64-wide blocks past p / 2.
                let a = Matrix::<R>::new_with((n, m), |i, l| entry((i + l / 64) % 8) * r);
                let b = Matrix::<R>::new_with((m, k), |_, j| entry((j + j / 64 * 2) % 8));
                let mut x = Matrix::<R>::from_flat((n, m), vec![DynMIntU32::zero(); n * m]);
                for i in 0..n {
                    for j in 0..m {
                        x[(i, j)] = a[i][j];
                    }
                }
                let y = Matrix::<R>::from_flat((m, k), b.data.iter().flatten().copied().collect());
                let c = x * y;
                assert_eq!(c.shape, (n, k));
                for i in 0..n {
                    for j in 0..k {
                        let sum: u128 = (0..m)
                            .map(|l| u128::from(a[i][l].inner()) * u128::from(b[l][j].inner()))
                            .sum();
                        assert_eq!(u128::from(c[(i, j)].inner()), sum % u128::from(p));
                    }
                }
            }
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_rectangular_product() {
        fn check<R>(m: usize, p: usize, mut f: impl FnMut() -> R::T)
        where
            R: SemiRing<T: Debug + PartialEq>,
        {
            let a = Matrix::<R>::new_with((5, m), |_, _| f());
            let b = Matrix::new_with((m, p), |_, _| f());
            let expected = Matrix::new_with((5, p), |i, j| {
                (0..m).fold(R::zero(), |s, k| R::add(&s, &R::mul(&a[i][k], &b[k][j])))
            });
            assert_eq!(a.mul_via_rows(&b), expected);
            assert_eq!(a * b, expected);
        }
        let mut rng = Xorshift::default();
        for (m, p) in [
            (0, 3),
            (6, 5),
            (6, 6),
            (6, 7),
            (6, 8),
            (31, 30),
            (31, 31),
            (32, 31),
            (32, 32),
            (128, 31),
            (128, 32),
            (129, 63),
            (129, 64),
        ] {
            check::<AddMulOperation<u64>>(m, p, || rng.random(0..1_000_000));
        }
        for p in [7, 8, 31, 32] {
            check::<AddMulOperation<f64>>(9, p, || f64::from(rng.random(-10..=10)));
        }
        for _ in 0..256 {
            for (m, p) in [(0, 3), (1, 1), (6, 8)] {
                check::<Triangular<i64>>(m, p, || std::array::from_fn(|_| rng.random(-10..=10)));
            }
            for p in [7, 8] {
                check::<MaxPlus<i64>>(5, p, || {
                    if rng.gen_bool(0.25) {
                        i64::MIN
                    } else {
                        rng.random(-10..=10)
                    }
                });
                check::<MinPlus<i64>>(5, p, || {
                    if rng.gen_bool(0.25) {
                        i64::MAX
                    } else {
                        rng.random(-10..=10)
                    }
                });
            }
        }
    }

    #[test]
    fn test_permanent() {
        let mut rng = Xorshift::default();
        for p in [6, u32::MAX] {
            DynMIntU32::set_mod(p);
            for n in 0..=9 {
                let a = Matrix::<R>::new_with((n, n), |_, _| rng.random(..));
                let mut columns: Vec<_> = (0..n).collect();
                let mut expected = DynMIntU32::zero();
                loop {
                    expected += columns
                        .iter()
                        .enumerate()
                        .fold(DynMIntU32::one(), |v, (i, &j)| v * a[i][j]);
                    if !columns.next_permutation() {
                        break;
                    }
                }
                assert_eq!(a.permanent(), expected);
            }
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_permanent_row_order() {
        type R = Triangular<i64>;
        let a = Matrix::<R>::new_with((9, 9), |i, j| {
            if i == j {
                [i as i64 + 2, 1, 1]
            } else {
                R::zero()
            }
        });
        let expected = (0..9).fold(R::one(), |v, i| R::mul(&v, &a[i][i]));
        assert_eq!(a.permanent(), expected);
    }
}
