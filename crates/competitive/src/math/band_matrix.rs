use super::{Field, Invertible};

/// One solution of Ax = b, or None if inconsistent. Each row has length 2w+1,
/// with the diagonal at offset w. Entries outside the matrix are ignored.
/// Prefer this to Matrix::solve_system_of_linear_equations for narrow bands.
/// Takes O(n(w+1)²) time and O(n(w+1)) space.
/// Only exact zero pivots are skipped. Floating-point inputs require a well-conditioned ordering.
pub fn solve_banded_system<R>(
    w: usize,
    rows: impl IntoIterator<Item = impl AsRef<[R::T]>>,
    b: &[R::T],
) -> Option<Vec<R::T>>
where
    R: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
{
    let n = b.len();
    let mut rows = rows.into_iter();
    let mut pivots: Vec<Option<std::ops::Range<usize>>> = vec![None; n];
    let mut coefficients = Vec::with_capacity(n * w);
    let mut x = vec![R::zero(); n];
    let mut row = Vec::with_capacity(2 * w + 1);
    'rows: for (i, mut rhs) in b.iter().cloned().enumerate() {
        let source = rows.next().unwrap();
        let source = source.as_ref();
        assert_eq!(source.len(), 2 * w + 1);
        let start = i.saturating_sub(w);
        let end = n.min(i + w + 1);
        row.clear();
        row.extend_from_slice(&source[start + w - i..end + w - i]);
        for j in start..end {
            let (factor, tail) = row[j - start..].split_first_mut().unwrap();
            if R::is_zero(factor) {
                continue;
            }
            if let Some(range) = &pivots[j] {
                // Earlier rows end no farther right, even when pivots arrive out of order.
                let values = &coefficients[range.clone()];
                R::add_scaled_assign(&mut tail[..values.len()], values, &R::neg(factor));
                R::sub_assign(&mut rhs, &R::mul(factor, &x[j]));
            } else {
                let inv = R::inv(factor);
                let offset = coefficients.len();
                coefficients.extend(tail.iter().map(|v| R::mul(v, &inv)));
                pivots[j] = Some(offset..coefficients.len());
                x[j] = R::mul(&rhs, &inv);
                continue 'rows;
            }
        }
        if !R::is_zero(&rhs) {
            return None;
        }
    }
    assert!(rows.next().is_none());
    for (j, pivot) in pivots.into_iter().enumerate().rev() {
        if let Some(range) = pivot {
            let values = &coefficients[range];
            let sum = R::dot_product(values, &x[j + 1..][..values.len()]);
            R::sub_assign(&mut x[j], &sum);
        }
    }
    Some(x)
}

/// One solution of a tridiagonal system in O(n) time, or None if inconsistent.
/// Prefer this to solve_banded_system with w = 1 when the diagonals are available
/// separately. It reuses the upper diagonal and right-hand side during elimination.
/// The lower and upper diagonals have length n-1 (zero for an empty system).
/// Only exact zero pivots are skipped. Floating-point inputs require a well-conditioned ordering.
pub fn solve_tridiagonal_system<R>(
    lower: &[R::T],
    diagonal: &[R::T],
    mut upper: Vec<R::T>,
    mut b: Vec<R::T>,
) -> Option<Vec<R::T>>
where
    R: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
{
    let n = b.len();
    assert_eq!(diagonal.len(), n);
    assert_eq!(lower.len(), n.saturating_sub(1));
    assert_eq!(upper.len(), lower.len());
    if n == 0 {
        return Some(b);
    }
    let mut pivot = diagonal[0].clone();
    let mut rhs = b[0].clone();
    let mut i = 0;
    let mut pairs = Vec::new();
    loop {
        if R::is_zero(&pivot) {
            if i + 1 == n || R::is_zero(&lower[i]) || R::is_zero(&upper[i]) {
                // Only the trailing, rank-deficient system needs general elimination.
                b[i] = rhs;
                let rows = (i..n).map(|j| {
                    let (lo, diag) = if j == i {
                        (R::zero(), R::zero())
                    } else {
                        (lower[j - 1].clone(), diagonal[j].clone())
                    };
                    [lo, diag, upper.get(j).cloned().unwrap_or_else(R::zero)]
                });
                let tail = solve_banded_system::<R>(1, rows, &b[i..])?;
                b.truncate(i);
                b.extend(tail);
                break;
            }
            // Row i fixes x[i+1]. Substitution leaves x[i] dependent on x[i+2].
            let x = R::div(&rhs, &upper[i]);
            let inv = R::inv(&lower[i]);
            let y = R::sub(&b[i + 1], &R::mul(&diagonal[i + 1], &x));
            b[i] = R::mul(&y, &inv);
            b[i + 1] = x;
            if i + 2 == n {
                break;
            }
            upper[i] = R::mul(&upper[i + 1], &inv);
            pairs.push(i);
            pivot = diagonal[i + 2].clone();
            rhs = R::sub(&b[i + 2], &R::mul(&lower[i + 1], &b[i + 1]));
            i += 2;
            continue;
        }
        if i + 1 == n {
            b[i] = R::div(&rhs, &pivot);
            break;
        }
        let inv = R::inv(&pivot);
        R::mul_assign(&mut upper[i], &inv);
        R::mul_assign(&mut rhs, &inv);
        pivot = R::sub(&diagonal[i + 1], &R::mul(&lower[i], &upper[i]));
        let next = R::sub(&b[i + 1], &R::mul(&lower[i], &rhs));
        b[i] = rhs;
        rhs = next;
        i += 1;
    }
    loop {
        let pair = pairs.pop();
        for j in (pair.map_or(0, |j| j + 2)..i).rev() {
            let delta = R::mul(&upper[j], &b[j + 1]);
            R::sub_assign(&mut b[j], &delta);
        }
        let Some(j) = pair else { break };
        let delta = R::mul(&upper[j], &b[j + 2]);
        R::sub_assign(&mut b[j], &delta);
        i = j;
    }
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AddMulOperation,
        math::{BlackBoxMatrix, Matrix},
        num::{One, Zero, mint_basic::DynMIntU32 as M},
        tools::{Xorshift, testutil::exhaustive_sequences},
    };

    type R = AddMulOperation<M>;

    #[test]
    fn test_tridiagonal_system() {
        M::set_mod(2);
        for n in 0usize..=5 {
            let off = n.saturating_sub(1);
            let bits = [M::zero(), M::one()];
            let vectors: Vec<_> = exhaustive_sequences(bits, n..=n).collect();
            let len = n + 2 * off;
            for input in exhaustive_sequences(bits, len..=len) {
                let (lower, rest) = input.split_at(off);
                let (diag, upper) = rest.split_at(n);
                let a = Matrix::<R>::new_with((n, n), |i, j| {
                    if i == j {
                        diag[i]
                    } else if i + 1 == j {
                        upper[i]
                    } else if j + 1 == i {
                        lower[j]
                    } else {
                        M::zero()
                    }
                });
                let images: Vec<_> = vectors.iter().map(|v| a.apply(v)).collect();
                for b in &vectors {
                    let x = solve_tridiagonal_system::<R>(lower, diag, upper.to_vec(), b.clone());
                    assert_eq!(x.is_some(), images.contains(b));
                    if let Some(x) = x {
                        assert_eq!(&a.apply(&x), b);
                    }
                }
            }
        }
        let mut rng = Xorshift::default();
        for p in [3, 998244353] {
            M::set_mod(p);
            for n in 1..=64 {
                let rows: Vec<[M; 3]> = (0..n)
                    .map(|_| std::array::from_fn(|_| rng.random(..)))
                    .collect();
                let a = Matrix::<R>::new_with((n, n), |i, j| {
                    if i.abs_diff(j) <= 1 {
                        rows[i][j + 1 - i]
                    } else {
                        M::zero()
                    }
                });
                let lower: Vec<_> = rows[1..].iter().map(|r| r[0]).collect();
                let diag: Vec<_> = rows.iter().map(|r| r[1]).collect();
                let upper: Vec<_> = rows[..n - 1].iter().map(|r| r[2]).collect();
                let v: Vec<_> = rng.random_iter(..).take(n).collect();
                for b in [a.apply(&v), v] {
                    let x = solve_tridiagonal_system::<R>(&lower, &diag, upper.clone(), b.clone());
                    assert_eq!(
                        x.is_some(),
                        a.solve_system_of_linear_equations(&b).is_some()
                    );
                    if let Some(x) = x {
                        assert_eq!(a.apply(&x), b);
                    }
                }
            }
        }
        M::set_mod(1_000_000_007);
    }

    #[test]
    fn test_banded_system() {
        let mut rng = Xorshift::default();
        for p in [3, 998244353] {
            M::set_mod(p);
            for n in 0usize..=36 {
                for w in 0..=n {
                    let rows: Vec<Vec<M>> = (0..n)
                        .map(|_| rng.random_iter(..).take(2 * w + 1).collect())
                        .collect();
                    let a = Matrix::<R>::new_with((n, n), |i, j| {
                        if i.abs_diff(j) <= w {
                            rows[i][j + w - i]
                        } else {
                            M::zero()
                        }
                    });
                    let v: Vec<_> = rng.random_iter(..).take(n).collect();
                    for b in [a.apply(&v), v] {
                        let x = solve_banded_system::<R>(w, &rows, &b);
                        assert_eq!(
                            x.is_some(),
                            a.solve_system_of_linear_equations(&b).is_some()
                        );
                        if let Some(x) = &x {
                            assert_eq!(a.apply(x), b);
                        }
                    }
                }
            }
        }
        M::set_mod(1_000_000_007);
    }
}
