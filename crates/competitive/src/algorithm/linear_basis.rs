use super::{Field, Invertible, ProductSum, SemiRing};
use std::{
    fmt::{self, Debug},
    sync::OnceLock,
};

/// Incremental basis over a field. Coordinates refer to the original independent
/// vectors in insertion order. Use `Matrix` when all rows are available at once
/// or `XorBasis` for bit-packed vectors over F2 of at most 64 bits.
/// Use `WeightedLinearBasis` to maximize the sum of weights instead.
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

/// Maintains a maximum-weight basis of all inserted vectors, even for negative weights.
/// Earlier insertions win ties. Elimination may skip divisions, so exact rationals overflow
/// and floats underflow at small widths. Use `LinearBasis` for coordinates or rollback,
/// or `WeightedXorBasis` for bit-packed vectors over F2 of at most 64 bits.
pub struct WeightedLinearBasis<F, W, V = Vec<<F as SemiRing>::T>>
where
    F: SemiRing,
{
    width: usize,
    rows: Vec<WeightedRow<F::T, V, W>>,
    next: usize,
    span: OnceLock<SpanChecks<F::T>>,
}

impl<F, W, V> Debug for WeightedLinearBasis<F, W, V>
where
    F: SemiRing<T: Debug>,
    W: Debug,
    V: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WeightedLinearBasis")
            .field("width", &self.width)
            .field("rows", &self.rows)
            .field("next", &self.next)
            .finish()
    }
}

impl<F, W, V> Clone for WeightedLinearBasis<F, W, V>
where
    F: SemiRing,
    W: Clone,
    V: Clone,
{
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            rows: self.rows.clone(),
            next: self.next,
            span: self.span.clone(),
        }
    }
}

impl<F, W, V> WeightedLinearBasis<F, W, V>
where
    F: SemiRing,
{
    pub fn new(width: usize) -> Self {
        Self {
            width,
            rows: Vec::new(),
            next: 0,
            span: OnceLock::new(),
        }
    }

    pub fn dimension(&self) -> usize {
        self.rows.len()
    }

    pub fn vectors(&self) -> impl Iterator<Item = (&V, &W)> {
        self.rows.iter().map(|(_, v, w, _)| (v, w))
    }
}

impl<F, W, V> WeightedLinearBasis<F, W, V>
where
    F: Field<T: PartialEq, Additive: Invertible, Multiplicative: Invertible>,
{
    const SHORT: usize = 24;

    /// Returns the discarded vector and weight, possibly the inserted pair itself,
    /// or `None` if the dimension increased.
    pub fn insert(&mut self, mut vector: V, mut weight: W) -> Option<(V, W)>
    where
        V: AsRef<[F::T]>,
        W: Ord,
    {
        assert_eq!(vector.as_ref().len(), self.width);
        let Some(mut pivot) = vector.as_ref().iter().position(|x| !F::is_zero(x)) else {
            return Some((vector, weight));
        };
        // Discard light dependent inputs early. The first two conditions wait until
        // the span test costs less than elimination.
        if self.next >= self.width
            && self
                .rows
                .last()
                .is_some_and(|(r, ..)| r.pivot + 1 == self.dimension())
            && self.rows.iter().all(|(_, _, w, _)| *w >= weight)
            && self.contains(vector.as_ref())
        {
            return Some((vector, weight));
        }
        let mut data = vector.as_ref().to_vec();
        let mut index = self.next;
        self.next += 1;
        let end = pivot.min(self.rows.len());
        let mut i = self.rows[..end].partition_point(|(r, ..)| r.pivot < pivot);
        for (row, v, w, inv) in &mut self.rows[i..] {
            if row.pivot > pivot {
                break;
            }
            i += 1;
            if row.pivot < pivot {
                continue;
            }

            // From its pivot on, each row is a nonzero multiple of its input
            // modulo higher-priority inputs.
            let swap = (&weight, row.index) > (&*w, index);
            if swap {
                std::mem::swap(&mut vector, v);
                std::mem::swap(&mut weight, w);
                std::mem::swap(&mut index, &mut row.index);
                std::mem::swap(&mut data, &mut row.data);
            }

            let factor = F::neg(&data[pivot]);
            let scale = &row.data[pivot];
            let tail = &mut data[pivot + 1..];
            if tail.len() < Self::SHORT {
                // Cross multiplication avoids an inverse on a short row.
                for (x, y) in tail.iter_mut().zip(&row.data[pivot + 1..]) {
                    let mut sum = F::product_sum();
                    sum.add_products([(scale, x), (&factor, y)]);
                    *x = sum.finish();
                }
            } else {
                if swap {
                    *inv = None;
                }
                let inv = inv.get_or_insert_with(|| F::inv(scale));
                F::add_scaled_assign(tail, &row.data[pivot + 1..], &F::mul(&factor, inv));
            }
            let Some(j) = tail.iter().position(|x| !F::is_zero(x)) else {
                return Some((vector, weight));
            };
            pivot += j + 1;
        }
        let row = Row { pivot, data, index };
        self.rows.insert(i, (row, vector, weight, None));
        // The residual still extends the old span after all exchanges.
        if let Some(checks) = self.span.get_mut() {
            Self::extend_span(checks, pivot - i, &self.rows[i..]);
        }
        None
    }

    pub fn contains(&self, vector: &[F::T]) -> bool {
        assert_eq!(vector.len(), self.width);
        if self.dimension() == self.width {
            return true;
        }
        let checks = self.span.get_or_init(|| {
            let mut checks = (0..self.width).map(|j| (j, Vec::new())).collect();
            for (i, (row, ..)) in self.rows.iter().enumerate().rev() {
                Self::extend_span(&mut checks, row.pivot, &self.rows[i..]);
            }
            checks
        });
        let values = (checks[0].0 != self.dimension()).then(|| Self::project(vector, &self.rows));
        let x = values.as_deref().unwrap_or(vector);
        checks
            .iter()
            .all(|(j, c)| F::dot_product(c, &x[..c.len()]) == vector[*j])
    }

    fn project(v: &[F::T], rows: &[WeightedRow<F::T, V, W>]) -> Vec<F::T> {
        rows.iter().map(|(r, ..)| v[r.pivot].clone()).collect()
    }

    fn extend_span(checks: &mut SpanChecks<F::T>, k: usize, rows: &[WeightedRow<F::T, V, W>]) {
        let data = &rows[0].0.data;
        let (p, removed) = checks.remove(k);
        let i = removed.len();
        let y = Self::project(data, &rows[1..]);
        let inv = F::inv(&data[p]);
        for (j, c) in &mut checks[k..] {
            let dot = F::dot_product(&c[i..], &y[..c.len() - i]);
            let t = F::mul(&F::sub(&data[*j], &dot), &inv);
            F::add_scaled_assign(&mut c[..i], &removed, &F::neg(&t));
            c.insert(i, t);
        }
    }
}

type WeightedRow<T, V, W> = (Row<T>, V, W, Option<T>);

// Each free column with its coefficients in terms of the preceding pivot columns.
type SpanChecks<T> = Vec<(usize, Vec<T>)>;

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
        num::{
            One, Zero,
            mint_basic::{DynMIntU32, MInt998244353 as M},
        },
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

    #[test]
    fn test_weighted_basis() {
        DynMIntU32::set_mod(5);
        let mut rng = Xorshift::default();
        for n in (0..=12).chain([24, 25, 26]) {
            for trial in 0..if n <= 12 { 192 } else { 2 } {
                let delay = if trial % 2 == 0 { 0 } else { n / 2 };
                let input: Vec<_> = (0..2 * n + 4)
                    .map(|i| {
                        let mut v: Vec<DynMIntU32> = rng.random_iter(..).take(n).collect();
                        if trial % 4 == 1 && i < delay {
                            v[..2 * i].fill(DynMIntU32::zero());
                            v[2 * i] = DynMIntU32::one();
                        } else if n == 26 {
                            v[0] = DynMIntU32::zero();
                        }
                        (v, rng.random(-2i32..=2))
                    })
                    .collect();
                let mut basis = WeightedLinearBasis::<AddMulOperation<DynMIntU32>, _, _>::new(n);
                let mut selected = Vec::new();
                for (i, (v, w)) in input.iter().enumerate() {
                    let mut order: Vec<_> = (0..=i).collect();
                    order.sort_by_key(|&j| std::cmp::Reverse(input[j].1));
                    let mut span = LinearBasis::<AddMulOperation<DynMIntU32>>::new(n);
                    order.retain(|&j| span.insert(&input[j].0));
                    selected.push(i);
                    let discarded = selected
                        .iter()
                        .find(|j| !order.contains(j))
                        .map(|&j| (&input[j].0, input[j].1));
                    assert_eq!(basis.insert(v, *w), discarded);
                    assert_eq!(basis.dimension(), order.len());
                    assert_eq!(basis.vectors().count(), order.len());
                    for &j in &order {
                        let (x, y) = &input[j];
                        assert!(basis.vectors().any(|(&a, b)| std::ptr::eq(a, x) && b == y));
                    }
                    if i + 1 >= delay {
                        for (x, _) in &input {
                            assert_eq!(basis.contains(x), span.contains(x));
                        }
                    }
                    if i == n {
                        basis = basis.clone();
                    }
                    selected = order;
                }
            }
        }
    }
}
