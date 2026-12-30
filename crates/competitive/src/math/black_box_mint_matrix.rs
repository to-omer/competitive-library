use super::{
    AddMulOperation, BlackBoxMatrix, BlackBoxMatrixImpl, ConvolveSteps, DotProduct,
    FormalPowerSeries, Fps, MInt, MIntConvert, MIntDotProduct, Xorshift, Zero,
};

/// Randomized algorithms for square matrices over a large prime field.
/// A random projection can miss factors of the minimal polynomial.
pub trait BlackBoxMIntMatrix<M>: BlackBoxMatrix<AddMulOperation<MInt<M>>>
where
    M: MIntDotProduct<Inner = u32> + MIntConvert<u32> + MIntConvert<u64> + MIntConvert<usize>,
{
    /// Monic minimal polynomial, constant term first.
    fn minimal_polynomial(&self) -> Vec<MInt<M>> {
        let (n, m) = self.shape();
        assert_eq!(n, m);
        let mut rng = Xorshift::new();
        let b = (0..n).map(|_| MInt::from(rng.rand64())).collect();
        projected_polynomial(self, b, &mut rng)
    }

    /// Computes A^k b. For k > 3n a projection may miss a factor, giving an
    /// unverified result (failure probability at most n / p for a uniform projection).
    fn apply_pow<C>(&self, mut b: Vec<MInt<M>>, k: usize) -> Vec<MInt<M>>
    where
        C: ConvolveSteps<T = Vec<MInt<M>>>,
    {
        let (n, m) = self.shape();
        assert_eq!(n, m);
        assert_eq!(n, b.len());
        if k == 0 || b.iter().all(Zero::is_zero) {
            return b;
        }
        if k <= 3 * n {
            for _ in 0..k {
                b = self.apply(&b);
            }
            return b;
        }
        // A constant polynomial cannot annihilate a nonzero initial vector.
        let p = loop {
            let p = projected_polynomial(self, b.clone(), &mut Xorshift::new());
            if p.len() > 1 {
                break p;
            }
        };
        let polynomial: FormalPowerSeries<MInt<M>, C> = FormalPowerSeries::from_vec(p);
        evaluate(self, &b, &polynomial.pow_mod(k).data)
    }

    /// A nonzero determinant is exact. Zero may also mean both random projections
    /// failed to recover a full-degree polynomial after preconditioning. For n = 10,000
    /// and p = 998244353 this risk is below 0.26% under independent uniform sampling.
    /// For explicit sparse entries, SparseMatrix::determinant uses deterministic elimination.
    fn black_box_determinant(&self) -> MInt<M> {
        let (n, m) = self.shape();
        assert_eq!(n, m);
        let mut rng = Xorshift::new();
        for mix in [false, true] {
            let d: Vec<MInt<M>> = (0..n)
                .map(|_| MInt::from(1 + rng.rand(u64::from(M::get_mod() - 1))))
                .collect();
            let scaled = BlackBoxMatrixImpl::new((n, n), |v: &[MInt<M>]| {
                let mut w = self.apply(v);
                for (w, d) in w.iter_mut().zip(&d) {
                    *w *= d;
                }
                if mix {
                    // A unit lower bidiagonal factor preserves the determinant and
                    // makes an invertible diagonal matrix cyclic even with repeated entries.
                    for i in (1..n).rev() {
                        let v = w[i - 1];
                        w[i] += v;
                    }
                }
                w
            });
            let b = (0..n).map(|_| MInt::from(rng.rand64())).collect();
            let p = projected_polynomial(&scaled, b, &mut rng);
            if p[0].is_zero() {
                break;
            }
            if p.len() == n + 1 {
                let det = if n % 2 == 0 { p[0] } else { -p[0] };
                return det / d.into_iter().product::<MInt<M>>();
            }
        }
        MInt::zero()
    }

    /// Returns a verified solution of Ax = b, including for singular A.
    /// None means the system is inconsistent or a randomized test failed.
    /// Testing a candidate annihilator on one uniform vector can miss a solution
    /// with probability at most 1/p, in addition to projection and preconditioning errors.
    /// Use Matrix::solve_system_of_linear_equations for a dense system or a nullspace basis.
    fn black_box_linear_equation(&self, b: Vec<MInt<M>>) -> Option<Vec<MInt<M>>> {
        let (n, m) = self.shape();
        assert_eq!(n, m);
        assert_eq!(n, b.len());
        let mut rng = Xorshift::new();
        let p = projected_polynomial(self, b.clone(), &mut rng);
        if p[0].is_zero() {
            // For p = t q, minimality of the projected recurrence implies q(A)b != 0.
            // A solution would give p(A)x = q(A)b, so p cannot annihilate A.
            if p.len() == n + 1 {
                return None;
            }
            let v: Vec<_> = (0..n).map(|_| MInt::from(rng.rand64())).collect();
            if evaluate(self, &v, &p).iter().all(Zero::is_zero) {
                return None;
            }
        } else if let Some(x) = solve(self, &b, p) {
            return Some(x);
        }
        // A nilpotent block at zero can keep b in im A but outside im A².
        // Mix the columns by invertible shears and solve (A P)y = b, then x = P y.
        let levels = n.next_power_of_two().ilog2();
        let shears: Vec<_> = (0..levels)
            .chain((0..levels.saturating_sub(1)).rev())
            .map(|level| {
                let pairs: Vec<(MInt<M>, MInt<M>)> = (0..n / 2)
                    .map(|_| (MInt::from(rng.rand64()), MInt::from(rng.rand64())))
                    .collect();
                (1 << level, pairs)
            })
            .collect();
        let mix = |v: &[MInt<M>]| {
            let mut v = v.to_vec();
            for &(step, ref pairs) in &shears {
                for (chunk, coeffs) in v.chunks_mut(2 * step).zip(pairs.chunks(step)) {
                    let (lo, hi) = chunk.split_at_mut(step.min(chunk.len()));
                    for ((x, y), &(a, b)) in lo.iter_mut().zip(hi).zip(coeffs) {
                        *x += a * *y;
                        *y += b * *x;
                    }
                }
            }
            v
        };
        let mixed = BlackBoxMatrixImpl::new((n, n), |v: &[MInt<M>]| self.apply(&mix(v)));
        let p = projected_polynomial(&mixed, b.clone(), &mut rng);
        if p[0].is_zero() {
            return None;
        }
        solve(&mixed, &b, p).map(|y| mix(&y))
    }
}

impl<M, B> BlackBoxMIntMatrix<M> for B
where
    M: MIntDotProduct<Inner = u32> + MIntConvert<u32> + MIntConvert<u64> + MIntConvert<usize>,
    B: BlackBoxMatrix<AddMulOperation<MInt<M>>>,
{
}

fn projected_polynomial<M>(
    matrix: &(impl BlackBoxMatrix<AddMulOperation<MInt<M>>> + ?Sized),
    mut b: Vec<MInt<M>>,
    rng: &mut Xorshift,
) -> Vec<MInt<M>>
where
    M: MIntDotProduct<Inner = u32> + MIntConvert<u32> + MIntConvert<u64> + MIntConvert<usize>,
{
    let n = b.len();
    let u: Vec<_> = (0..n).map(|_| MInt::from(rng.rand64())).collect();
    let sequence: Vec<_> = (0..2 * n)
        .map(|i| {
            if i != 0 {
                b = matrix.apply(&b);
            }
            MInt::dot_product(&b, &u)
        })
        .collect();
    let polynomial: Fps<M> = FormalPowerSeries::berlekamp_massey(&sequence);
    polynomial.reversed().data
}

fn evaluate<M>(
    matrix: &(impl BlackBoxMatrix<AddMulOperation<MInt<M>>> + ?Sized),
    b: &[MInt<M>],
    coefficients: &[MInt<M>],
) -> Vec<MInt<M>>
where
    M: MIntDotProduct,
{
    let mut x = vec![MInt::zero(); b.len()];
    for (i, c) in coefficients.iter().rev().enumerate() {
        if i != 0 {
            x = matrix.apply(&x);
        }
        MInt::add_scaled_assign(&mut x, b, c);
    }
    x
}

fn solve<M>(
    matrix: &(impl BlackBoxMatrix<AddMulOperation<MInt<M>>> + ?Sized),
    b: &[MInt<M>],
    mut p: Vec<MInt<M>>,
) -> Option<Vec<MInt<M>>>
where
    M: MIntDotProduct,
{
    let scale = -p[0].inv();
    for c in &mut p[1..] {
        *c *= scale;
    }
    let x = evaluate(matrix, b, &p[1..]);
    (matrix.apply(&x) == b).then_some(x)
}
