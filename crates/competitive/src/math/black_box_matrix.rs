use super::{Field, Invertible, Matrix, ProductSum, SemiRing};
use std::{
    fmt::{self, Debug},
    marker::PhantomData,
};

pub trait BlackBoxMatrix<R>
where
    R: SemiRing,
{
    fn apply(&self, v: &[R::T]) -> Vec<R::T>;

    fn shape(&self) -> (usize, usize);
}

impl<R> BlackBoxMatrix<R> for Matrix<R>
where
    R: SemiRing,
{
    fn apply(&self, v: &[R::T]) -> Vec<R::T> {
        assert_eq!(self.shape.1, v.len());
        self.data.iter().map(|row| R::dot_product(row, v)).collect()
    }

    fn shape(&self) -> (usize, usize) {
        self.shape
    }
}

pub struct SparseMatrix<R>
where
    R: SemiRing,
{
    shape: (usize, usize),
    // Empty offsets denote the zero matrix.
    offsets: Vec<usize>,
    entries: Vec<(usize, R::T)>,
}

impl<R> Debug for SparseMatrix<R>
where
    R: SemiRing<T: Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SparseMatrix")
            .field("shape", &self.shape)
            .field("offsets", &self.offsets)
            .field("entries", &self.entries)
            .finish()
    }
}

impl<R> Clone for SparseMatrix<R>
where
    R: SemiRing,
{
    fn clone(&self) -> Self {
        Self {
            shape: self.shape,
            offsets: self.offsets.clone(),
            entries: self.entries.clone(),
        }
    }
}

impl<R> SparseMatrix<R>
where
    R: SemiRing,
{
    pub fn new(shape: (usize, usize)) -> Self {
        Self {
            shape,
            offsets: vec![],
            entries: vec![],
        }
    }
    pub fn new_with<F>(shape: (usize, usize), f: F) -> Self
    where
        R: SemiRing<T: PartialEq>,
        F: Fn(usize, usize) -> R::T,
    {
        let mut matrix = Self::new(shape);
        for i in 0..shape.0 {
            matrix.offsets.push(matrix.entries.len());
            for j in 0..shape.1 {
                let v = f(i, j);
                if !R::is_zero(&v) {
                    matrix.entries.push((j, v));
                }
            }
        }
        matrix.offsets.push(matrix.entries.len());
        matrix
    }
    /// Duplicate entries are added together.
    pub fn from_nonzero(shape: (usize, usize), nonzero: Vec<(usize, usize, R::T)>) -> Self {
        if nonzero.is_empty() {
            return Self::new(shape);
        }
        let mut offsets = vec![0; shape.0 + 1];
        let counts = &mut offsets[..shape.0];
        for &(i, _, _) in &nonzero {
            counts[i] += 1;
        }
        for i in 1..=shape.0 {
            offsets[i] += offsets[i - 1];
        }
        let mut entries = vec![(0, R::zero()); nonzero.len()];
        for (i, j, value) in nonzero.into_iter().rev() {
            offsets[i] -= 1;
            entries[offsets[i]] = (j, value);
        }
        Self {
            shape,
            offsets,
            entries,
        }
    }
}

impl<R> SparseMatrix<R>
where
    R: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
{
    /// Deterministic sparse elimination. Use black_box_determinant when only products are available.
    pub fn determinant(&self) -> R::T {
        assert_eq!(self.shape.0, self.shape.1);
        let n = self.shape.0;
        let mut columns = vec![Vec::<(usize, R::T)>::new(); n];
        for (i, row) in self.rows().enumerate() {
            for &(j, ref value) in row {
                let column = &mut columns[j];
                if let Some((_, x)) = column.last_mut().filter(|(last, _)| *last == i) {
                    R::add_assign(x, value);
                } else {
                    column.push((i, value.clone()));
                }
            }
        }
        let mut degrees = vec![0; n];
        for column in &mut columns {
            column.retain(|(i, value)| {
                if R::is_zero(value) {
                    false
                } else {
                    degrees[*i] += 1;
                    true
                }
            });
        }
        let mut order: Vec<_> = (0..n).collect();
        order.sort_unstable_by_key(|&j| columns[j].len());
        let mut lower: Vec<Vec<(usize, R::T)>> = vec![Vec::new(); n];
        let mut pivots: Vec<Option<usize>> = vec![None; n];
        let mut x = vec![R::zero(); n];
        let mut seen = vec![0; n];
        let mut stack = Vec::new();
        let mut support = Vec::new();
        let mut determinant = R::one();
        for (k, &j) in order.iter().enumerate() {
            support.clear();
            for &(i, _) in &columns[j] {
                if seen[i] == k + 1 {
                    continue;
                }
                seen[i] = k + 1;
                x[i] = R::zero();
                stack.push((i, 0));
                while let Some((i, next)) = stack.last_mut() {
                    if *next < lower[*i].len() {
                        let row = lower[*i][*next].0;
                        *next += 1;
                        if seen[row] != k + 1 {
                            seen[row] = k + 1;
                            x[row] = R::zero();
                            stack.push((row, 0));
                        }
                        continue;
                    }
                    support.push(*i);
                    stack.pop();
                }
            }
            for &(i, ref value) in &columns[j] {
                x[i] = value.clone();
            }
            let mut pivot = None;
            for &i in support.iter().rev() {
                if pivots[i].is_some() {
                    let factor = R::neg(&x[i]);
                    for &(row, ref value) in &lower[i] {
                        R::add_assign(&mut x[row], &R::mul(&factor, value));
                    }
                } else if !R::is_zero(&x[i]) && pivot.is_none_or(|p| degrees[i] < degrees[p]) {
                    pivot = Some(i);
                }
            }
            let Some(pivot) = pivot else { return R::zero() };
            R::mul_assign(&mut determinant, &x[pivot]);
            let inv = R::inv(&x[pivot]);
            pivots[pivot] = Some(k);
            lower[pivot] = support
                .iter()
                .filter(|&&i| pivots[i].is_none() && !R::is_zero(&x[i]))
                .map(|&i| (i, R::mul(&x[i], &inv)))
                .collect();
        }
        for mut permutation in [order, pivots.into_iter().map(Option::unwrap).collect()] {
            for i in 0..n {
                while permutation[i] != i {
                    let j = permutation[i];
                    permutation.swap(i, j);
                    determinant = R::neg(&determinant);
                }
            }
        }
        determinant
    }
}

impl<R> From<Matrix<R>> for SparseMatrix<R>
where
    R: SemiRing<T: PartialEq>,
{
    fn from(mat: Matrix<R>) -> Self {
        Self::new_with(mat.shape, |i, j| mat[(i, j)].clone())
    }
}

impl<R> From<SparseMatrix<R>> for Matrix<R>
where
    R: SemiRing,
{
    fn from(smat: SparseMatrix<R>) -> Self {
        let mut mat = Matrix::zeros(smat.shape);
        for (i, row) in smat.rows().enumerate() {
            for &(j, ref value) in row {
                R::add_assign(&mut mat[(i, j)], value);
            }
        }
        mat
    }
}

impl<R> BlackBoxMatrix<R> for SparseMatrix<R>
where
    R: SemiRing,
{
    fn apply(&self, v: &[R::T]) -> Vec<R::T> {
        assert_eq!(self.shape.1, v.len());
        let mut res = vec![R::zero(); self.shape.0];
        let mut view = [R::product_sum()];
        if let Some((p, x, _, block)) = ProductSum::modular_view(v, &mut view) {
            let accumulate = |mut total: u64, part: &[(usize, R::T)]| {
                for &(j, ref value) in part {
                    let a = ProductSum::modular_view(
                        std::slice::from_ref(value),
                        &mut [R::product_sum()],
                    )
                    .unwrap()
                    .1[0];
                    total += u64::from(a) * u64::from(x[j]);
                }
                total
            };
            for (z, mut row) in res.iter_mut().zip(self.rows()) {
                let mut total = 0;
                while row.len() > block {
                    let (part, rest) = row.split_at(block);
                    total = accumulate(total, part) % u64::from(p);
                    row = rest;
                }
                let mut sum = R::product_sum();
                ProductSum::modular_view(&[], std::slice::from_mut(&mut sum))
                    .unwrap()
                    .2[0] = accumulate(total, row);
                *z = sum.finish();
            }
        } else {
            for (z, row) in res.iter_mut().zip(self.rows()) {
                let mut sum = R::product_sum();
                for &(j, ref value) in row {
                    sum.add_products([(value, &v[j])]);
                }
                *z = sum.finish();
            }
        }
        res
    }

    fn shape(&self) -> (usize, usize) {
        self.shape
    }
}

pub struct BlackBoxMatrixImpl<R, F> {
    shape: (usize, usize),
    apply_fn: F,
    _marker: PhantomData<fn() -> R>,
}

impl<R, F> Debug for BlackBoxMatrixImpl<R, F>
where
    F: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlackBoxMatrixImpl")
            .field("shape", &self.shape)
            .field("apply_fn", &self.apply_fn)
            .finish()
    }
}

impl<R, F> Clone for BlackBoxMatrixImpl<R, F>
where
    F: Clone,
{
    fn clone(&self) -> Self {
        Self {
            shape: self.shape,
            apply_fn: self.apply_fn.clone(),
            _marker: PhantomData,
        }
    }
}

impl<R, F> BlackBoxMatrixImpl<R, F> {
    pub fn new(shape: (usize, usize), apply_fn: F) -> Self {
        Self {
            shape,
            apply_fn,
            _marker: PhantomData,
        }
    }
}

impl<R, F> BlackBoxMatrix<R> for BlackBoxMatrixImpl<R, F>
where
    R: SemiRing,
    F: Fn(&[R::T]) -> Vec<R::T>,
{
    fn apply(&self, v: &[R::T]) -> Vec<R::T> {
        assert_eq!(self.shape.1, v.len());
        (self.apply_fn)(v)
    }

    fn shape(&self) -> (usize, usize) {
        self.shape
    }
}

impl<R> SparseMatrix<R>
where
    R: SemiRing,
{
    fn rows(&self) -> impl Iterator<Item = &[(usize, R::T)]> {
        self.offsets.windows(2).map(|p| &self.entries[p[0]..p[1]])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AddMulOperation, MaxPlus},
        math::{BlackBoxMIntMatrix, Convolve998244353},
        num::{One, Zero, mint_basic::DynMIntU32, montgomery::MInt998244353},
        rand,
        tools::{Xorshift, testutil::Triangular},
    };

    type R = AddMulOperation<MInt998244353>;

    fn random_matrix(rng: &mut Xorshift, shape: (usize, usize)) -> Matrix<R> {
        if rng.gen_bool(0.5) {
            Matrix::<R>::new_with(shape, |_, _| rng.random(..))
        } else if rng.gen_bool(0.5) {
            let r = rng.randf();
            Matrix::<R>::new_with(shape, |_, _| {
                if rng.gen_bool(r) {
                    rng.random(..)
                } else {
                    MInt998244353::zero()
                }
            })
        } else {
            let mut mat = Matrix::<R>::new_with(shape, |_, _| rng.random(..));
            let i0 = rng.random(0..shape.0);
            let i1 = rng.random(0..shape.0);
            let x: MInt998244353 = rng.random(..);
            for j in 0..shape.1 {
                mat[(i0, j)] = mat[(i1, j)] * x;
            }
            mat
        }
    }

    fn shifts() -> impl Iterator<Item = SparseMatrix<R>> {
        (0..=23).map(|n| {
            SparseMatrix::from_nonzero(
                (n, n),
                (1..n).map(|i| (i - 1, i, MInt998244353::one())).collect(),
            )
        })
    }

    fn sparse_matrices() -> impl Iterator<Item = SparseMatrix<R>> {
        let mut rng = Xorshift::default();
        let max = MInt998244353::new_unchecked(MInt998244353::get_mod() - 1);
        [0, 1, 2, 33].into_iter().map(move |n| {
            let mut entries = Vec::new();
            for i in 0..n {
                entries.extend((0..i).map(|_| (i, 0, max)));
                entries.push((i, i, rng.random(..)));
            }
            rng.shuffle(&mut entries);
            SparseMatrix::from_nonzero((n, n), entries)
        })
    }

    #[test]
    fn test_apply() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30, m: 1..30);
            let mat = random_matrix(&mut rng, (n, m));
            let smat = SparseMatrix::from(mat.clone());
            let v: Vec<_> = (0..m).map(|_| rng.random(..)).collect();
            let av = mat.apply(&v);
            let asv = smat.apply(&v);
            assert_eq!(av, asv);
        }
        type M = DynMIntU32;
        for p in [1, 1 << 31, u32::MAX] {
            M::set_mod(p);
            let max = M::new_unchecked(p - 1);
            for n in [0, 1, 2, 19] {
                let mut entries = Vec::new();
                for i in 0..n {
                    entries.extend((0..i).map(|_| (i, 1, max)));
                    entries.extend((0..i).map(|_| (i, rng.random(0..7), rng.random(..))));
                }
                rng.shuffle(&mut entries);
                let v = [max; 7];
                let mut expected = vec![M::zero(); n];
                for &(i, j, x) in &entries {
                    expected[i] += x * v[j];
                }
                let a = SparseMatrix::<AddMulOperation<M>>::from_nonzero((n, 7), entries);
                assert_eq!(a.apply(&v), expected);
            }
        }
        // One extra term would overflow the second block with its carried remainder.
        M::set_mod(20_971_531);
        let max = M::new_unchecked(M::get_mod() - 1);
        let mut entries = vec![(0, 0, max); 41_942];
        entries.push((0, 0, M::new(41_943)));
        entries.extend(std::iter::repeat_n((0, 0, max), 41_943));
        let expected = entries.iter().map(|e| e.2 * max).sum();
        let a = SparseMatrix::<AddMulOperation<M>>::from_nonzero((1, 1), entries);
        assert_eq!(a.apply(&[max]), [expected]);
        M::set_mod(1_000_000_007);
        let a = SparseMatrix::<MaxPlus<i64>>::from_nonzero(
            (3, 2),
            vec![(2, 1, 7), (0, 0, -6), (2, 1, 3)],
        );
        assert_eq!(a.apply(&[3, 4]), [-3, i64::MIN, 11]);
        type T = Triangular<i64>;
        let v = [[1, 2, 3], [4, 5, 6]];
        let entries = [(0, 1, [2, 3, 5]), (1, 0, [7, 11, 13]), (0, 0, [17, 19, 23])];
        let mut expected = [T::zero(); 2];
        for &(i, j, val) in &entries {
            T::add_assign(&mut expected[i], &T::mul(&val, &v[j]));
        }
        let a = SparseMatrix::<T>::from_nonzero((2, 2), entries.to_vec());
        assert_eq!(a.apply(&v), expected);
    }

    #[test]
    fn test_minimal_polynomial() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30);
            let a = random_matrix(&mut rng, (n, n));
            let p = a.minimal_polynomial();
            assert!(!p.is_empty() && p.len() <= n + 1);
            assert!(p.iter().any(|x| !x.is_zero()));
            let mut res = Matrix::<R>::zeros((n, n));
            let mut pow = Matrix::<R>::eye((n, n));
            for p in p {
                for i in 0..n {
                    for j in 0..n {
                        res[(i, j)] += p * pow[(i, j)];
                    }
                }
                pow = &pow * &a;
            }
            assert_eq!(res, Matrix::<R>::zeros((n, n)));
        }
        for a in sparse_matrices() {
            let p = a.minimal_polynomial();
            assert_eq!(p.last(), Some(&MInt998244353::one()));
            assert!(p.len() <= a.shape.0 + 1);
            let dense = Matrix::from(a);
            let mut value = Matrix::zeros(dense.shape);
            for c in p.into_iter().rev() {
                value = value * &dense;
                for i in 0..dense.shape.0 {
                    value[i][i] += c;
                }
            }
            assert_eq!(value, Matrix::zeros(dense.shape));
        }
        let a = Matrix::<R>::new_with((9, 9), |i, j| {
            MInt998244353::from(if i == j { i % 3 } else { 0 })
        });
        assert_eq!(
            a.minimal_polynomial(),
            [0, 2, -3, 1].map(MInt998244353::from)
        );
    }

    #[test]
    fn test_apply_pow() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30, k: 0..1_000_000_000);
            let a = random_matrix(&mut rng, (n, n));
            let b: Vec<_> = (0..n).map(|_| rng.random(..)).collect();
            let expected = a.clone().pow(k).apply(&b);
            let result = a.apply_pow::<Convolve998244353>(b, k);
            assert_eq!(result, expected);
        }
        for shift in shifts() {
            let n = shift.shape.0;
            let v: Vec<_> = rng.random_iter(..).take(n).collect();
            let f = BlackBoxMatrixImpl::new((n, n), |x: &[MInt998244353]| shift.apply(x));
            let zeros = vec![MInt998244353::zero(); n];
            assert_eq!(f.apply_pow::<Convolve998244353>(zeros.clone(), 1000), zeros);
            assert_eq!(f.apply_pow::<Convolve998244353>(v, 1000), zeros);
        }
        let max = MInt998244353::new_unchecked(MInt998244353::get_mod() - 1);
        for a in sparse_matrices() {
            let n = a.shape.0;
            let dense = Matrix::from(a.clone());
            let v = vec![max; n];
            for k in [0, 3 * n, 3 * n + 1, 1000000007] {
                assert_eq!(
                    a.apply_pow::<Convolve998244353>(v.clone(), k),
                    dense.clone().pow(k).apply(&v)
                );
            }
        }
    }

    #[test]
    fn test_sparse_determinant() {
        let mut rng = Xorshift::new_with_seed(94623);
        for _ in 0..500 {
            let n = rng.random(0..40);
            let count = rng.random(0..n * n * 2 + 1);
            let mut entries = Vec::new();
            for _ in 0..count {
                let i = rng.random(0..n);
                let j = rng.random(0..n);
                let value: MInt998244353 = rng.random(..);
                entries.push((i, j, value));
                if rng.gen_bool(0.25) {
                    entries.push((i, j, -value));
                }
            }
            let sparse = SparseMatrix::<R>::from_nonzero((n, n), entries);
            let expected = Matrix::from(sparse.clone()).determinant();
            assert_eq!(sparse.determinant(), expected);
        }
    }

    #[test]
    fn test_black_box_determinant() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30);
            let mut a = random_matrix(&mut rng, (n, n));
            let result = a.black_box_determinant();
            let expected = a.determinant();
            assert_eq!(result, expected);
        }
        for shift in shifts() {
            assert_eq!(
                shift.black_box_determinant(),
                MInt998244353::from(usize::from(shift.shape.0 == 0))
            );
        }
        for a in sparse_matrices() {
            let expected = Matrix::from(a.clone()).determinant();
            assert_eq!(a.black_box_determinant(), expected);
        }
        type M = DynMIntU32;
        M::set_mod(1009);
        let n = 150;
        let entries = (0..n).map(|i| (i, i, M::one())).collect();
        let eye = SparseMatrix::<AddMulOperation<M>>::from_nonzero((n, n), entries);
        let mut found = false;
        for _ in 0..64 {
            let d = eye.black_box_determinant();
            assert!(d.is_zero() || d.is_one());
            found |= d.is_one();
        }
        assert!(found);
        M::set_mod(1_000_000_007);
    }

    #[test]
    fn test_black_box_linear_equation() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30);
            let a = random_matrix(&mut rng, (n, n));
            let b: Vec<_> = (0..n).map(|_| rng.random(..)).collect();
            let x = a.black_box_linear_equation(b.clone());
            assert_eq!(
                x.is_some(),
                a.solve_system_of_linear_equations(&b).is_some()
            );
            if let Some(x) = x {
                assert_eq!(a.apply(&x), b);
            }
        }
        for shift in shifts() {
            let n = shift.shape.0;
            let v: Vec<_> = rng.random_iter(..).take(n).collect();
            let mut b = shift.apply(&v);
            let x = shift.black_box_linear_equation(b.clone()).unwrap();
            assert_eq!(shift.apply(&x), b);
            if n > 0 {
                b[n - 1] = MInt998244353::one();
                assert!(shift.black_box_linear_equation(b).is_none());
            }
        }
        for n in 2..=4 {
            for rows in 1usize..1 << n {
                for cols in 1usize..1 << n {
                    if rows.count_ones() != cols.count_ones() {
                        continue;
                    }
                    let indices = |mask: usize| (0..n).filter(move |i| mask >> i & 1 != 0);
                    let entries = indices(rows)
                        .zip(indices(cols))
                        .map(|(i, j)| (i, j, MInt998244353::one()))
                        .collect();
                    let a = SparseMatrix::from_nonzero((n, n), entries);
                    let v: Vec<_> = rng.random_iter(..).take(n).collect();
                    let b = a.apply(&v);
                    let x = a.black_box_linear_equation(b.clone()).unwrap();
                    assert_eq!(a.apply(&x), b);
                }
            }
        }
        type M = DynMIntU32;
        M::set_mod(3);
        for n in (0..=8).cycle().take(1024) {
            let a = Matrix::<AddMulOperation<M>>::new_with((n, n), |_, _| rng.random(..));
            let b: Vec<_> = rng.random_iter(..).take(n).collect();
            if let Some(x) = a.black_box_linear_equation(b.clone()) {
                assert_eq!(a.apply(&x), b);
            }
        }
        M::set_mod(1_000_000_007);
    }

    #[test]
    fn test_sparse_to_dense() {
        let mut rng = Xorshift::default();
        for n in 0..=64 {
            let mut entries = Vec::new();
            let mut expected = Matrix::<R>::zeros((n, 7));
            for i in 0..n {
                for _ in 0..i {
                    let j = rng.random(0..7);
                    let value: MInt998244353 = rng.random(..);
                    entries.push((i, j, value));
                    expected[i][j] += value;
                }
            }
            rng.shuffle(&mut entries);
            let a = SparseMatrix::from_nonzero((n, 7), entries);
            assert_eq!(Matrix::from(a), expected);
        }
    }
}
