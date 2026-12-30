use super::{Associative, Invertible, Magma, Monoid, ProductSum, Ring, SemiRing, Unital};
#[cfg(all(target_arch = "x86_64", not(target_feature = "avx2")))]
use super::{SimdBackend, simd_backend};
use std::{
    array::from_fn,
    fmt::{self, Debug},
    ops::{Add, AddAssign, Index, IndexMut, Mul, MulAssign, Neg, Sub, SubAssign},
};

/// Inline storage for small, statically sized matrices, typically of order 2 to 8.
/// Prefer Matrix for runtime dimensions and for MInt998244353 from order 16,
/// where its specialized SIMD product can be faster.
/// A square ArrayMatrix is itself the monoid of matrix products in left-to-right order.
// Naming the element type makes scalar and matrix MulAssign impls disjoint.
pub struct ArrayMatrix<R, const H: usize, const W: usize = H, T = <R as SemiRing>::T>(
    pub [[R::T; W]; H],
)
where
    R: SemiRing<T = T>;

impl<R, const H: usize, const W: usize> Clone for ArrayMatrix<R, H, W>
where
    R: SemiRing,
{
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<R, const H: usize, const W: usize> Copy for ArrayMatrix<R, H, W> where R: SemiRing<T: Copy> {}

impl<R, const H: usize, const W: usize> Debug for ArrayMatrix<R, H, W>
where
    R: SemiRing<T: Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<R, const H: usize, const W: usize> PartialEq for ArrayMatrix<R, H, W>
where
    R: SemiRing<T: PartialEq>,
{
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<R, const H: usize, const W: usize> Eq for ArrayMatrix<R, H, W> where R: SemiRing<T: Eq> {}

impl<R, const H: usize, const W: usize> Index<usize> for ArrayMatrix<R, H, W>
where
    R: SemiRing,
{
    type Output = [R::T; W];
    fn index(&self, i: usize) -> &Self::Output {
        &self.0[i]
    }
}

impl<R, const H: usize, const W: usize> IndexMut<usize> for ArrayMatrix<R, H, W>
where
    R: SemiRing,
{
    fn index_mut(&mut self, i: usize) -> &mut Self::Output {
        &mut self.0[i]
    }
}

impl<R, const H: usize, const K: usize> ArrayMatrix<R, H, K>
where
    R: SemiRing,
{
    #[inline]
    pub fn new_with(mut f: impl FnMut(usize, usize) -> R::T) -> Self {
        Self(from_fn(|i| from_fn(|j| f(i, j))))
    }

    pub fn zeros() -> Self {
        Self::new_with(|_, _| R::zero())
    }

    pub fn transpose(&self) -> ArrayMatrix<R, K, H> {
        ArrayMatrix::new_with(|i, j| self[j][i].clone())
    }

    #[inline]
    pub fn apply(&self, v: &[R::T; K]) -> [R::T; H] {
        self.product(v.as_chunks().0).map(|[x]| x)
    }
}

impl<R, const N: usize> ArrayMatrix<R, N>
where
    R: SemiRing,
{
    pub fn eye() -> Self {
        Self::new_with(|i, j| if i == j { R::one() } else { R::zero() })
    }

    pub fn pow(self, n: usize) -> Self {
        <Self as Monoid>::pow(self, n)
    }
}

macro_rules! impl_array_matrix_pairwise_binop {
    ($op:ident, $method:ident, $assign:ident, $method_assign:ident $(where [$($clauses:tt)*])?) => {
        impl<R, const H: usize, const W: usize> $assign<&Self> for ArrayMatrix<R, H, W>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            #[inline]
            fn $method_assign(&mut self, rhs: &Self) {
                for (a, b) in self.0.as_flattened_mut().iter_mut().zip(rhs.0.as_flattened()) {
                    R::$method_assign(a, b);
                }
            }
        }
        impl<R, const H: usize, const W: usize> $assign for ArrayMatrix<R, H, W>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            fn $method_assign(&mut self, rhs: Self) {
                self.$method_assign(&rhs);
            }
        }
        impl<R, const H: usize, const W: usize> $op for ArrayMatrix<R, H, W>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            type Output = Self;
            fn $method(mut self, rhs: Self) -> Self {
                self.$method_assign(&rhs);
                self
            }
        }
        impl<R, const H: usize, const W: usize> $op<&Self> for ArrayMatrix<R, H, W>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            type Output = Self;
            #[inline]
            fn $method(mut self, rhs: &Self) -> Self {
                self.$method_assign(rhs);
                self
            }
        }
        impl<R, const H: usize, const W: usize> $op<ArrayMatrix<R, H, W>> for &ArrayMatrix<R, H, W>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            type Output = ArrayMatrix<R, H, W>;
            #[inline]
            fn $method(self, rhs: ArrayMatrix<R, H, W>) -> Self::Output {
                self.$method(&rhs)
            }
        }
        impl<R, const H: usize, const W: usize> $op for &ArrayMatrix<R, H, W>
        where
            R: SemiRing,
            $($($clauses)*)?
        {
            type Output = ArrayMatrix<R, H, W>;
            fn $method(self, rhs: Self) -> Self::Output {
                ArrayMatrix::new_with(|i, j| R::$method(&self[i][j], &rhs[i][j]))
            }
        }
    };
}

impl_array_matrix_pairwise_binop!(Add, add, AddAssign, add_assign);
impl_array_matrix_pairwise_binop!(Sub, sub, SubAssign, sub_assign where [R: SemiRing<Additive: Invertible>]);

impl<R, const H: usize, const W: usize> Neg for ArrayMatrix<R, H, W>
where
    R: SemiRing<Additive: Invertible>,
{
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        -&self
    }
}

impl<R, const H: usize, const W: usize> Neg for &ArrayMatrix<R, H, W>
where
    R: SemiRing<Additive: Invertible>,
{
    type Output = ArrayMatrix<R, H, W>;
    fn neg(self) -> Self::Output {
        ArrayMatrix::new_with(|i, j| R::neg(&self[i][j]))
    }
}

macro_rules! impl_array_matrix_mul {
    ($lhs:ty, $rhs:ty) => {
        impl<R, const H: usize, const K: usize, const W: usize> Mul<$rhs> for $lhs
        where
            R: SemiRing,
        {
            type Output = ArrayMatrix<R, H, W>;
            #[inline(always)]
            fn mul(self, rhs: $rhs) -> Self::Output {
                ArrayMatrix(self.product(&rhs.0))
            }
        }
    };
}

impl_array_matrix_mul!(ArrayMatrix<R, H, K>, ArrayMatrix<R, K, W>);
impl_array_matrix_mul!(ArrayMatrix<R, H, K>, &ArrayMatrix<R, K, W>);
impl_array_matrix_mul!(&ArrayMatrix<R, H, K>, ArrayMatrix<R, K, W>);
impl_array_matrix_mul!(&ArrayMatrix<R, H, K>, &ArrayMatrix<R, K, W>);

impl<R, T, const H: usize, const W: usize> MulAssign<&T> for ArrayMatrix<R, H, W, T>
where
    R: SemiRing<T = T>,
{
    fn mul_assign(&mut self, rhs: &T) {
        for a in self.0.as_flattened_mut() {
            R::mul_assign(a, rhs);
        }
    }
}

impl<R, const H: usize, const N: usize> MulAssign<ArrayMatrix<R, N>> for ArrayMatrix<R, H, N>
where
    R: SemiRing,
{
    #[inline]
    fn mul_assign(&mut self, rhs: ArrayMatrix<R, N>) {
        *self *= &rhs;
    }
}

impl<R, T, const H: usize, const N: usize> MulAssign<&ArrayMatrix<R, N, N, T>>
    for ArrayMatrix<R, H, N, T>
where
    R: SemiRing<T = T>,
{
    #[inline]
    fn mul_assign(&mut self, rhs: &ArrayMatrix<R, N>) {
        if ProductSum::modular_view(&[], &mut [R::product_sum()]).is_some() {
            *self = &*self * rhs;
        } else {
            for row in &mut self.0 {
                *row = Self::row_product(row, &rhs.0);
            }
        }
    }
}

impl<R, const N: usize> Magma for ArrayMatrix<R, N>
where
    R: SemiRing,
{
    type T = Self;
    #[inline(always)]
    fn operate(x: &Self, y: &Self) -> Self {
        x * y
    }
    fn operate_assign(x: &mut Self, y: &Self) {
        *x *= y;
    }
}

impl<R, const N: usize> Associative for ArrayMatrix<R, N> where R: SemiRing {}

impl<R, const N: usize> Unital for ArrayMatrix<R, N>
where
    R: SemiRing,
{
    fn unit() -> Self {
        Self::eye()
    }
}

impl<R, const H: usize, const K: usize> ArrayMatrix<R, H, K>
where
    R: SemiRing,
{
    #[inline(always)]
    fn product<const W: usize>(&self, rhs: &[[R::T; W]]) -> [[R::T; W]; H] {
        // Keep short rows, single terms and builds that already have AVX2 in the caller.
        #[cfg(all(target_arch = "x86_64", not(target_feature = "avx2")))]
        if W >= 8 && K >= 2 && ProductSum::modular_view(&[], &mut [R::product_sum()]).is_some() {
            crate::avx_helper!(@versions avx512, avx2;
                <R, const H: usize, const K: usize, const W: usize>(
                    lhs: &ArrayMatrix<R, H, K>, rhs: &[[R::T; W]]
                ) -> [[R::T; W]; H]
                where R: SemiRing {
                    lhs.product_inner(rhs)
                }
            );
            // SAFETY: the dispatcher checks all features used by the selected version.
            return crate::avx_helper!(@dispatch simd_backend, SimdBackend;
                unsafe { avx512(self, rhs) }, unsafe { avx2(self, rhs) }, self.product_inner(rhs)
            );
        }
        self.product_inner(rhs)
    }

    #[inline(always)]
    fn product_inner<const W: usize>(&self, rhs: &[[R::T; W]]) -> [[R::T; W]; H] {
        let mut out = ArrayMatrix::<R, H, W>::zeros();
        if let Some((p, x, _, _)) =
            ProductSum::modular_view(self.0.as_flattened(), &mut [R::product_sum()])
            && let Some((_, y, _, _)) =
                ProductSum::modular_view(rhs.as_flattened(), &mut [R::product_sum()])
        {
            let z = out.0.as_flattened_mut();
            if K as u128 * u128::from(p - 1).pow(2) <= u128::from(u64::MAX) {
                Self::residue_product::<W, false>(x, y, z, p);
            } else {
                Self::residue_product::<W, true>(x, y, z, p);
            }
            return out.0;
        }
        for i in 0..H {
            out[i] = Self::row_product(&self[i], rhs);
        }
        out.0
    }

    #[inline(always)]
    fn residue_product<const W: usize, const REDUCE: bool>(
        x: &[u32],
        y: &[u32],
        z: &mut [R::T],
        p: u32,
    ) {
        for i in 0..H {
            let mut sums: [_; W] = from_fn(|_| R::product_sum());
            let (_, _, raw, block) = ProductSum::modular_view(&[], &mut sums).unwrap();
            let mut start = 0;
            while start < K {
                let end = if REDUCE {
                    (start + block.min(K)).min(K)
                } else {
                    K
                };
                for k in start..end {
                    for j in 0..W {
                        raw[j] += u64::from(x[i * K + k]) * u64::from(y[k * W + j]);
                    }
                }
                start = end;
                if start < K {
                    for s in &mut *raw {
                        *s %= u64::from(p);
                    }
                }
            }
            for (j, sum) in sums.into_iter().enumerate() {
                z[i * W + j] = sum.finish_modular(p, K);
            }
        }
    }

    #[inline]
    fn row_product<const W: usize>(x: &[R::T; K], rhs: &[[R::T; W]]) -> [R::T; W] {
        let mut row = from_fn(|_| R::zero());
        for k in 0..K {
            R::add_scaled_assign(&mut row, &rhs[k], &x[k]);
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{AddMulOperation, DotProduct, MaxPlus, MinPlus},
        data_structure::SegmentTree,
        math::Matrix,
        num::{One, mint_basic::DynMIntU32, montgomery::MInt998244353 as M},
        tools::{Xorshift, testutil::Triangular},
    };

    #[test]
    fn test_apply() {
        let mut rng = Xorshift::default();
        for _ in 0..64 {
            let a = ArrayMatrix::<AddMulOperation<M>, 3, 4>::new_with(|_, _| rng.random(..));
            let v = from_fn(|_| rng.random(..));
            let av = a.apply(&v);
            for i in 0..3 {
                assert_eq!(av[i], (0..4).map(|j| a[i][j] * v[j]).sum());
            }
        }
    }

    #[test]
    fn test_mul_assign() {
        fn check<R>(mut f: impl FnMut() -> R::T)
        where
            R: SemiRing<T: Debug + Copy + PartialEq>,
        {
            for _ in 0..64 {
                let mut a = ArrayMatrix::<R, 4>::new_with(|_, _| f());
                let b = ArrayMatrix::new_with(|_, _| f());
                let mut c = a;
                let mut d = a;
                let expected = from_fn(|i| {
                    from_fn(|j| {
                        (0..4).fold(R::zero(), |s, k| R::add(&s, &R::mul(&a[i][k], &b[k][j])))
                    })
                });
                a *= &b;
                c *= b;
                ArrayMatrix::operate_assign(&mut d, &b);
                assert_eq!(a.0, expected);
                assert_eq!(c.0, expected);
                assert_eq!(d.0, expected);
            }
        }
        let mut rng = Xorshift::default();
        check::<AddMulOperation<M>>(|| rng.random(..));
        check::<Triangular<i64>>(|| from_fn(|_| rng.random(-10..=10)));
    }

    #[test]
    fn test_product_bounds() {
        fn check<const K: usize, T>(max: T)
        where
            T: DotProduct + One + Copy + Debug + PartialEq,
        {
            let a = ArrayMatrix::<AddMulOperation<T>, 1, K>([[max; K]]);
            let expected = (0..K).fold(T::zero(), |s, _| s + max * max);
            assert_eq!(a.apply(&[max; K]), [expected]);
        }
        let max = M::new_unchecked(M::get_mod() - 1);
        check::<8, _>(max);
        check::<17, _>(max);
        check::<18, _>(max);
        check::<19, _>(max);
        for p in [1, 1 << 31, (1 << 31) + 1] {
            DynMIntU32::set_mod(p);
            check::<4, _>(DynMIntU32::new_unchecked(p - 1));
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_product_monoid() {
        fn check<R, const N: usize>(infinity: i64, best: fn(i64, i64) -> i64)
        where
            R: SemiRing<T = i64>,
        {
            let mut rng = Xorshift::default();
            let mut tree = SegmentTree::<ArrayMatrix<R, N>>::new(31);
            let mut values = [ArrayMatrix::eye(); 31];
            for i in 0..2048 {
                let k = i % values.len();
                let a = ArrayMatrix::new_with(|_, _| {
                    if i % 2 == 0 && rng.gen_bool(0.25) {
                        infinity
                    } else {
                        rng.random(-100..=100)
                    }
                });
                values[k] = a;
                tree.set(k, a);
                let l = rng.random(0..=k);
                let r = rng.random(k + 1..=values.len());
                let mut expected = [[infinity; N]; N];
                for (i, row) in expected.iter_mut().enumerate() {
                    row[i] = 0;
                }
                for v in &values[l..r] {
                    expected = from_fn(|i| {
                        from_fn(|j| {
                            (0..N)
                                .filter(|&h| expected[i][h] != infinity && v[h][j] != infinity)
                                .map(|h| expected[i][h] + v[h][j])
                                .fold(infinity, best)
                        })
                    });
                }
                assert_eq!(tree.fold(l..r).0, expected);
                assert_eq!(tree.fold(l..l), ArrayMatrix::eye());
            }
        }
        check::<MaxPlus<i64>, 3>(i64::MIN, i64::max);
        check::<MinPlus<i64>, 3>(i64::MAX, i64::min);
    }

    #[test]
    fn test_pow() {
        type R = AddMulOperation<M>;
        let mut rng = Xorshift::default();
        for k in 0..4096 {
            let a = ArrayMatrix::<R, 4>::new_with(|_, _| rng.random(..));
            let b = Matrix::<R>::new_with((4, 4), |i, j| a[i][j]).pow(k);
            assert_eq!(a.pow(k), ArrayMatrix::new_with(|i, j| b[i][j]));
        }
    }

    #[test]
    fn test_rectangular_product() {
        fn check<R, const K: usize, const W: usize>(mut f: impl FnMut() -> R::T)
        where
            R: SemiRing<T: Debug + PartialEq>,
        {
            let a = ArrayMatrix::<R, 5, K>::new_with(|_, _| f());
            let b = ArrayMatrix::<R, K, W>::new_with(|_, _| f());
            let c = &a * &b;
            for i in 0..5 {
                for j in 0..W {
                    let expected =
                        (0..K).fold(R::zero(), |s, k| R::add(&s, &R::mul(&a[i][k], &b[k][j])));
                    assert_eq!(c[i][j], expected);
                }
            }
        }
        let mut rng = Xorshift::default();
        DynMIntU32::set_mod(u32::MAX);
        check::<AddMulOperation<DynMIntU32>, 32, 7>(|| rng.random(..));
        DynMIntU32::set_mod(1_000_000_007);
        let empty =
            ArrayMatrix::<AddMulOperation<M>, 2, 0>::zeros() * ArrayMatrix::<_, 0, 3>::zeros();
        assert_eq!(empty, ArrayMatrix::zeros());
        let a = ArrayMatrix::<Triangular<i64>, 2, 3>::new_with(|_, _| {
            from_fn(|_| rng.random(-10..=10))
        });
        let b = ArrayMatrix::<Triangular<i64>, 3, 4>::new_with(|_, _| {
            from_fn(|_| rng.random(-10..=10))
        });
        let lhs = Matrix::<Triangular<i64>>::new_with((2, 3), |i, j| a[i][j]);
        let rhs = Matrix::new_with((3, 4), |i, j| b[i][j]);
        let product = lhs * rhs;
        let expected = ArrayMatrix::new_with(|i, j| product[i][j]);
        assert_eq!(Mul::mul(&a, &b), expected);
        assert_eq!(a * b, expected);
        assert_eq!(a.mul(&b), expected);
        assert_eq!(Mul::mul(&a, b), expected);
        for _ in 0..1024 {
            check::<AddMulOperation<M>, 3, 1>(|| rng.random(..));
            check::<AddMulOperation<M>, 1, 8>(|| rng.random(..));
            check::<AddMulOperation<M>, 2, 8>(|| rng.random(..));
            check::<AddMulOperation<M>, 16, 9>(|| rng.random(..));
            check::<AddMulOperation<M>, 19, 7>(|| rng.random(..));
            check::<Triangular<i64>, 1, 1>(|| from_fn(|_| rng.random(-10..=10)));
            check::<Triangular<i64>, 3, 1>(|| from_fn(|_| rng.random(-10..=10)));
            check::<MaxPlus<i64>, 5, 1>(|| rng.random(-10..=10));
        }
    }

    #[test]
    fn test_transpose() {
        let a = ArrayMatrix::<AddMulOperation<i64>, 2, 3>([[1, 2, 3], [4, 5, 6]]);
        assert_eq!(a.transpose().0, [[1, 4], [2, 5], [3, 6]]);
    }

    #[test]
    fn test_add() {
        let mut rng = Xorshift::default();
        for _ in 0..64 {
            let a = ArrayMatrix::<AddMulOperation<M>, 3, 4>::new_with(|_, _| rng.random(..));
            let b = ArrayMatrix::new_with(|_, _| rng.random(..));
            let expected = ArrayMatrix::new_with(|i, j| a[i][j] + b[i][j]);
            assert_eq!(a + b, expected);
            assert_eq!(a.add(&b), expected);
            assert_eq!(Add::add(&a, b), expected);
            assert_eq!(Add::add(&a, &b), expected);
            let mut c = a;
            c += b;
            assert_eq!(c, expected);
        }
    }

    #[test]
    fn test_eq() {
        let a = ArrayMatrix::<AddMulOperation<i64>, 2>::eye();
        let mut b = a;
        assert_eq!(a, b);
        b[1][0] = 1;
        assert_ne!(a, b);
    }

    #[test]
    fn test_sub() {
        let a = ArrayMatrix::<AddMulOperation<i64>, 2, 3>([[0, 2, -3], [7, -5, 6]]);
        let b = ArrayMatrix([[1, -2, 4], [3, 5, -1]]);
        let expected = ArrayMatrix([[-1, 4, -7], [4, -10, 7]]);
        assert_eq!(a - b, expected);
        assert_eq!(a.sub(&b), expected);
        assert_eq!(Sub::sub(&a, b), expected);
        assert_eq!(Sub::sub(&a, &b), expected);
    }

    #[test]
    fn test_sub_assign() {
        let mut a = ArrayMatrix::<AddMulOperation<i64>, 2, 3>([[0, 2, -3], [7, -5, 6]]);
        let b = ArrayMatrix([[1, -2, 4], [3, 5, -1]]);
        let expected = a - b;
        let mut c = a;
        a -= &b;
        c -= b;
        assert_eq!(a, expected);
        assert_eq!(c, expected);
    }

    #[test]
    fn test_neg() {
        let a = ArrayMatrix::<AddMulOperation<i64>, 2, 3>([[0, 2, -3], [7, -5, 6]]);
        let expected = ArrayMatrix([[0, -2, 3], [-7, 5, -6]]);
        assert_eq!(-a, expected);
        assert_eq!(Neg::neg(&a), expected);
    }

    #[test]
    fn test_scalar_mul_assign() {
        type R = Triangular<i64>;
        let mut rng = Xorshift::default();
        let mut a = ArrayMatrix::<R, 2, 3>::new_with(|_, _| from_fn(|_| rng.random(-10..=10)));
        let k = [2, -3, 7];
        let expected = ArrayMatrix::new_with(|i, j| R::mul(&a[i][j], &k));
        a *= &k;
        assert_eq!(a, expected);
    }
}
