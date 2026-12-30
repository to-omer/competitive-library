use super::{Field, Invertible, SemiRing};
use std::fmt::{self, Debug};

/// Incremental basis over a field. Coordinates refer to the original independent
/// vectors in insertion order. Use `Matrix` when all rows are available at once
/// or `XorBasis` for bit-packed vectors over F2 of at most 64 bits.
pub struct LinearBasis<F>
where
    F: SemiRing,
{
    width: usize,
    rows: Vec<Row<F::T>>,
    history_len: usize,
}

impl<F> Debug for LinearBasis<F>
where
    F: SemiRing<T: Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinearBasis")
            .field("width", &self.width)
            .field("rows", &self.rows)
            .field("history_len", &self.history_len)
            .finish()
    }
}

impl<F> Clone for LinearBasis<F>
where
    F: SemiRing,
{
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            rows: self.rows.clone(),
            history_len: self.history_len,
        }
    }
}

impl<F> LinearBasis<F>
where
    F: SemiRing,
{
    pub fn new(width: usize) -> Self {
        Self {
            width,
            rows: Vec::new(),
            history_len: 0,
        }
    }

    pub fn dimension(&self) -> usize {
        self.rows.len()
    }

    pub fn history_len(&self) -> usize {
        self.history_len
    }

    /// Undoes the last insertion, if any.
    pub fn undo(&mut self) {
        self.rollback(self.history_len.saturating_sub(1));
    }

    /// Undoes insertions until `history_len() <= len`, counting dependent insertions.
    pub fn rollback(&mut self, len: usize) {
        while self.rows.last().is_some_and(|row| row.index >= len) {
            self.rows.pop();
        }
        self.history_len = self.history_len.min(len);
    }
}

impl<F> LinearBasis<F>
where
    F: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
{
    /// Returns whether the dimension increased. Each call advances the history.
    pub fn insert(&mut self, vector: &[F::T]) -> bool {
        let index = self.history_len;
        self.history_len += 1;
        if self.dimension() == self.width {
            assert_eq!(vector.len(), self.width);
            return false;
        }
        let mut data = self.eliminate(vector, true);
        let Some(pivot) = data[..self.width].iter().position(|x| !F::is_zero(x)) else {
            return false;
        };
        // The pivot is -1 and the suffix after the vector represents its negation.
        let inv = F::inv(&data[pivot]);
        let scale = F::neg(&inv);
        for x in &mut data[pivot..] {
            F::mul_assign(x, &scale);
        }
        data.push(inv);
        self.rows.push(Row { pivot, data, index });
        true
    }

    pub fn contains(&self, vector: &[F::T]) -> bool {
        if self.dimension() == self.width {
            assert_eq!(vector.len(), self.width);
            return true;
        }
        self.eliminate(vector, false).iter().all(F::is_zero)
    }

    /// Returns the coefficients in insertion order, or `None` outside the space.
    pub fn find(&self, vector: &[F::T]) -> Option<Vec<F::T>> {
        let mut data = self.eliminate(vector, true);
        if !data[..self.width].iter().all(F::is_zero) {
            return None;
        }
        data.drain(..self.width);
        Some(data)
    }

    fn eliminate(&self, vector: &[F::T], coordinates: bool) -> Vec<F::T> {
        assert_eq!(vector.len(), self.width);
        let mut data =
            Vec::with_capacity(self.width + if coordinates { self.dimension() + 1 } else { 0 });
        data.extend_from_slice(vector);
        for row in &self.rows {
            if coordinates {
                data.push(F::zero());
            }
            let p = row.pivot;
            if !F::is_zero(&data[p]) {
                let n = data.len();
                let factor = data[p].clone();
                F::add_scaled_assign(&mut data[p..], &row.data[p..n], &factor);
            }
        }
        data
    }
}

#[derive(Debug, Clone)]
struct Row<T> {
    pivot: usize,
    data: Vec<T>,
    index: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AddMulOperation,
        num::{One, Zero, mint_basic::MInt998244353 as M},
        tools::Xorshift,
    };

    #[test]
    fn test_coordinates() {
        let mut rng = Xorshift::default();
        for _ in 0..12 {
            for n in (0..=16).chain([31, 32, 33, 64, 65, 127]) {
                let mut b = LinearBasis::<AddMulOperation<M>>::new(n);
                let mut vectors = Vec::new();
                let mut order: Vec<_> = (0..n).collect();
                rng.shuffle(&mut order);
                for i in 0..=n {
                    let mut x = vec![M::zero(); n];
                    let coeff: Vec<_> = rng
                        .random_iter(0..998244353u32)
                        .take(i)
                        .map(M::from)
                        .collect();
                    for (v, &a) in vectors.iter().zip(&coeff) {
                        for (x, &y) in x.iter_mut().zip(v) {
                            *x += a * y;
                        }
                    }
                    assert!(b.contains(&x));
                    assert_eq!(b.find(&x), Some(coeff));
                    assert!(!b.insert(&x));
                    if i == n {
                        break;
                    }
                    x[order[i]] += M::from(rng.random(1..998244353u32));
                    for &j in &order[i + 1..] {
                        x[j] += M::from(rng.random(0..998244353u32));
                    }
                    assert!(!b.contains(&x));
                    assert_eq!(b.find(&x), None);
                    assert!(b.insert(&x));
                    vectors.push(x);
                }
                assert_eq!(b.dimension(), n);
            }
        }
    }

    #[test]
    fn test_undo() {
        let mut rng = Xorshift::default();
        for _ in 0..9 {
            for n in 0..=64 {
                let mut basis = LinearBasis::<AddMulOperation<M>>::new(n);
                let mut vectors = Vec::new();
                let mut order: Vec<_> = (0..n).collect();
                rng.shuffle(&mut order);
                basis.insert(&vec![M::zero(); n]);
                for (i, &j) in order.iter().enumerate() {
                    let mut v = vec![M::zero(); n];
                    v[j] = M::one();
                    for &k in &order[i + 1..] {
                        v[k] = M::from(rng.random(0..998244353u32));
                    }
                    assert!(basis.insert(&v));
                    assert!(!basis.insert(&v));
                    vectors.push(v);
                }
                let mut copy = basis.clone();
                copy.rollback(2 * n + 2);
                assert_eq!(copy.history_len(), 2 * n + 1);
                for (i, v) in vectors.iter().enumerate().rev() {
                    copy.undo();
                    assert!(copy.contains(v));
                    copy.rollback(2 * i + 1);
                    assert_eq!(copy.dimension(), i);
                    assert!(!copy.contains(v));
                    assert!(copy.insert(v));
                    assert_eq!(copy.find(v).unwrap()[i], M::one());
                    copy.undo();
                }
                copy.rollback(0);
                copy.undo();
                assert_eq!(copy.history_len(), 0);
                assert_eq!(basis.dimension(), n);
                basis.rollback(0);
                assert_eq!(basis.dimension(), 0);
            }
        }
    }
}
