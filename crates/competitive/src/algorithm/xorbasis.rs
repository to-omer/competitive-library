use super::RangeBoundsExt;
#[cfg(target_arch = "x86_64")]
use super::{SimdBackend, simd_backend};
use std::ops::RangeBounds;

/// A growable XOR basis with coordinates in O(dimension) space.
/// Equality compares the spanned spaces, ignoring insertion order and history.
#[derive(Debug, Clone, Default)]
pub struct XorBasisBase<I = ()> {
    rows: Vec<Row<I>>,
    history_len: I,
}

/// A basis with coordinates in insertion order.
pub type XorBasis = XorBasisBase;
/// Also counts all insertions for index recovery and rollback.
pub type UndoableXorBasis = XorBasisBase<usize>;

impl<I> XorBasisBase<I> {
    pub fn new() -> Self
    where
        I: Default,
    {
        Self::default()
    }

    /// Returns the minimum remainder and the coordinates of the removed part.
    /// Bit i refers to the i-th successful insertion, starting at zero.
    pub fn reduce(&self, mut x: u64) -> (u64, u64) {
        let mut coord = 0;
        for row in &self.rows {
            let y = x ^ row.value;
            coord ^= std::hint::select_unpredictable(y < x, row.coord, 0);
            x = x.min(y);
        }
        (x, coord)
    }
}

impl XorBasis {
    /// Returns whether the dimension increased.
    pub fn insert(&mut self, x: u64) -> bool {
        if x == 0 {
            return false;
        }
        if self.rows.capacity() == 0 {
            // Bypass Vec's grow path on the first insertion for many small bases.
            self.rows = Vec::with_capacity(4);
        }
        self.insert_row(x, ())
    }
}

impl<I> XorBasisBase<I> {
    /// Returns the coordinate mask of x, or `None` if x is outside the space.
    pub fn find(&self, x: u64) -> Option<u64> {
        let (value, coord) = self.reduce(x);
        (value == 0).then_some(coord)
    }

    /// Returns original vectors whose XOR is x, or `None` if x is outside the space.
    pub fn basis(&self, x: u64) -> Option<Vec<u64>> {
        let coord = self.find(x)?;
        Some(self.selected(coord).map(|r| r.original).collect())
    }

    /// XORs the vectors selected by a coordinate mask returned by `find`.
    pub fn combine(&self, coord: u64) -> u64 {
        self.selected(coord).fold(0, |x, r| x ^ r.original)
    }

    pub fn vectors(&self) -> impl ExactSizeIterator<Item = u64> + '_ {
        self.rows.iter().map(|r| r.original)
    }
}

impl XorBasis {
    /// Extends this basis by the other basis vectors in insertion order.
    pub fn merge(&mut self, other: &Self) {
        for x in other.vectors() {
            if self.dimension() == 64 {
                break;
            }
            self.insert(x);
        }
    }
}

impl UndoableXorBasis {
    /// Returns whether the dimension increased. Every call counts for undo and indices.
    pub fn insert(&mut self, x: u64) -> bool {
        let index = self.history_len;
        self.history_len += 1;
        self.insert_row(x, index)
    }

    /// Indices of one decomposition, counting zero and dependent insertions.
    pub fn indices(&self, x: u64) -> Option<Vec<usize>> {
        let coord = self.find(x)?;
        Some(self.selected(coord).map(|r| r.index).collect())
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
        while self.rows.last().is_some_and(|r| r.index >= len) {
            self.rows.pop();
        }
        self.history_len = self.history_len.min(len);
    }
}

impl FromIterator<u64> for XorBasis {
    fn from_iter<T>(iter: T) -> Self
    where
        T: IntoIterator<Item = u64>,
    {
        let mut basis = Self::new();
        for x in iter {
            basis.insert(x);
        }
        basis
    }
}

impl FromIterator<u64> for UndoableXorBasis {
    fn from_iter<T>(iter: T) -> Self
    where
        T: IntoIterator<Item = u64>,
    {
        let mut basis = Self::new();
        for x in iter {
            basis.insert(x);
        }
        basis
    }
}

impl<I> PartialEq for XorBasisBase<I> {
    fn eq(&self, other: &Self) -> bool {
        self.dimension() == other.dimension() && self.is_subset(other)
    }
}

impl<I> Eq for XorBasisBase<I> {}

/// Common operations on XOR spaces. The `xor` argument translates every
/// element by XOR before ordering. Counts use `u128` because the full
/// 64-dimensional space has 2^64 elements.
pub trait XorSpace: Sized {
    /// A triangular basis in elimination order.
    fn echelon(&self) -> impl DoubleEndedIterator<Item = u64>;

    /// Mask of the highest set bits of the echelon vectors.
    fn pivot_mask(&self) -> u64 {
        self.echelon().fold(0, |m, x| m | (1 << x.ilog2()))
    }

    fn dimension(&self) -> usize {
        self.pivot_mask().count_ones() as usize
    }

    fn contains(&self, x: u64) -> bool {
        self.min_xor(x) == 0
    }

    fn min_xor(&self, mut xor: u64) -> u64 {
        if self.dimension() == 64 {
            return 0;
        }
        for value in self.echelon() {
            xor = xor.min(xor ^ value);
        }
        xor
    }

    fn max_xor(&self, xor: u64) -> u64 {
        !self.min_xor(!xor)
    }

    fn min_nonzero(&self, xor: u64) -> Option<u64> {
        let min = self.min_xor(xor);
        if min != 0 {
            Some(min)
        } else {
            self.echelon().min()
        }
    }

    /// Returns the distinct translated value at the zero-based index.
    fn kth(&self, k: u128, xor: u64) -> Option<u64> {
        if k >= 1 << self.dimension() {
            return None;
        }
        if self.dimension() == 64 {
            return Some(k as u64);
        }
        // Pivot bits in order are the binary digits of the rank.
        let digits = deposit(k as u64, self.pivot_mask());
        Some(digits ^ self.min_xor(xor ^ digits))
    }

    /// Counts values strictly below v, whether or not v belongs to the space.
    fn rank(&self, v: u64, xor: u64) -> u128 {
        if self.dimension() == 64 {
            return v.into();
        }
        let pivots = self.pivot_mask();
        let diff = self.min_xor(xor ^ v);
        // The highest mismatching non-pivot bit decides the whole remaining block.
        let low = u64::MAX.checked_shr(diff.leading_zeros()).unwrap_or(0);
        let k = extract(v, pivots & !low);
        (u128::from(k) + u128::from(v ^ diff < v)) << (pivots & low).count_ones()
    }

    fn count_range<R>(&self, range: R, xor: u64) -> u128
    where
        R: RangeBounds<u64>,
    {
        let (start, end) = bounds(range);
        let Some(start) = start else {
            return 0;
        };
        let l = self.rank(start, xor);
        let r = end.map_or_else(|| 1 << self.dimension(), |v| self.rank(v, xor));
        r.saturating_sub(l)
    }

    /// Iterates over the translated values in ascending order. Reversed bounds give an empty range.
    fn range<R>(&self, range: R, xor: u64) -> impl DoubleEndedIterator<Item = u64>
    where
        R: RangeBounds<u64>,
    {
        let (start, end) = bounds(range);
        XorRange {
            space: self,
            xor,
            start,
            end,
            front: None,
            back: None,
            step: 0,
        }
    }

    fn mex(&self, xor: u64) -> u128 {
        if self.dimension() == 64 {
            1 << 64
        } else if self.min_xor(xor) == 0 {
            1 << self.pivot_mask().trailing_ones()
        } else {
            0
        }
    }

    /// Returns the unique reduced basis in increasing order.
    fn canonical(&self) -> Vec<u64> {
        if self.dimension() <= 1 {
            return self.echelon().collect();
        }
        let mut rows = [0; 64];
        let mut pivots = 0;
        for x in self.echelon() {
            let i = x.ilog2();
            rows[i as usize] = x;
            pivots |= 1 << i;
        }
        canonical(&rows, pivots)
    }

    #[inline]
    fn is_subset(&self, other: &impl XorSpace) -> bool {
        if other.dimension() == 64 {
            return true;
        }
        let d = self.dimension();
        if d > other.dimension() {
            return false;
        }
        if d <= 4 {
            return self.echelon().all(|x| other.contains(x));
        }
        let mut projected = [0; 64];
        if d <= 8 {
            project_impl(other, self, [0u64; 8], |x| x, &mut projected);
        } else if d <= 16 {
            project(other, self, [0u64; 16], |x| x, &mut projected);
        } else if d <= 32 {
            project(other, self, [0u64; 32], |x| x, &mut projected);
        } else {
            project(other, self, [0u64; 64], |x| x, &mut projected);
        }
        projected[..d].iter().all(|&x| x == 0)
    }

    /// Returns a basis of the intersection of two spaces.
    fn intersection(&self, other: &impl XorSpace) -> Vec<u64> {
        let d = other.dimension();
        if d > self.dimension() {
            return other.intersection(self);
        }
        if d <= 1 {
            return other.echelon().filter(|&x| self.contains(x)).collect();
        }
        if self.dimension() == 64 {
            return other.echelon().collect();
        }
        let mut projected = [0; 64];
        if d <= 4 {
            project_impl(self, other, [0u64; 4], |x| x, &mut projected);
        } else {
            let a = self.pivot_mask();
            let b = other.pivot_mask();
            // Consecutive low pivots span every vector below the first gap.
            if a.trailing_ones() + b.leading_zeros() >= 64 {
                return other.echelon().collect();
            }
            if a | b <= u32::MAX as u64 {
                project(self, other, [0u32; 32], |x| x as u32, &mut projected);
            } else if d <= 16 {
                project(self, other, [0u64; 16], |x| x, &mut projected);
            } else if d <= 32 {
                project(self, other, [0u64; 32], |x| x, &mut projected);
            } else {
                project(self, other, [0u64; 64], |x| x, &mut projected);
            }
        }
        // Each pivot in the quotient by self keeps a preimage in the other space.
        let mut pivots = [(0, 0); 64];
        let mut result = Vec::with_capacity(d);
        for (mut x, mut y) in projected.into_iter().zip(other.echelon()) {
            while x != 0 {
                let p = &mut pivots[x.ilog2() as usize];
                if p.0 == 0 {
                    *p = (x, y);
                    break;
                }
                x ^= p.0;
                y ^= p.1;
            }
            if x == 0 {
                result.push(y);
            }
        }
        result
    }

    /// Returns a basis of the orthogonal complement in the low `width` bits.
    /// Panics if `width > 64` or any vector needs more than `width` bits.
    fn orthogonal_complement(&self, width: usize) -> Vec<u64> {
        let pivots = self.pivot_mask();
        assert!(width <= 64 && pivots.leading_zeros() as usize >= 64 - width);
        let mask = ((1u128 << width) - 1) as u64 & !pivots;
        let mut free: Vec<_> = SetBits(mask).indices().map(|i| 1 << i).collect();
        // Reverse elimination order fixes all other pivot bits in this equation first.
        for value in self.echelon().rev() {
            let i = value.ilog2();
            for x in &mut free {
                *x |= u64::from((*x & value).count_ones() & 1) << i;
            }
        }
        free
    }
}

impl<I> XorSpace for XorBasisBase<I> {
    fn dimension(&self) -> usize {
        self.rows.len()
    }

    #[inline]
    fn echelon(&self) -> impl DoubleEndedIterator<Item = u64> {
        self.rows.iter().map(|r| r.value)
    }

    fn mex(&self, mut xor: u64) -> u128 {
        if self.dimension() == 64 {
            return 1 << 64;
        }
        let mut pivots = 0u64;
        for x in self.echelon() {
            xor = xor.min(xor ^ x);
            pivots |= 1 << x.ilog2();
        }
        u128::from(xor == 0) << pivots.trailing_ones()
    }
}

/// A basis indexed by pivot bit. Values must fit in `B` bits.
/// Uses 8(B + 1) bytes (520 for B = 64) with no heap allocation for insertion or merge.
/// Prefer this type for rank and k-th queries, or `XorBasis` for coordinates and sparse min/max queries.
/// Equality compares the spanned spaces, ignoring the choice of basis.
#[derive(Clone, Debug)]
pub struct PivotXorBasis<const B: usize = 64> {
    rows: [u64; B],
    pivots: u64,
}

impl<const B: usize> Default for PivotXorBasis<B> {
    fn default() -> Self {
        assert!(B <= 64);
        Self {
            rows: [0; B],
            pivots: 0,
        }
    }
}

impl<const B: usize> PivotXorBasis<B> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, mut x: u64) -> bool {
        while x != 0 {
            let i = x.ilog2() as usize;
            if self.rows[i] == 0 {
                self.rows[i] = x;
                self.pivots |= 1 << i;
                return true;
            }
            x ^= self.rows[i];
        }
        false
    }

    pub fn merge(&mut self, other: &Self) {
        let common = self.pivots & other.pivots;
        for i in SetBits(other.pivots & !self.pivots) {
            self.rows[i] = other.rows[i];
        }
        self.pivots |= other.pivots;
        for i in SetBits(common) {
            if self.pivots == ((1u128 << B) - 1) as u64 {
                break;
            }
            self.insert(other.rows[i] ^ self.rows[i]);
        }
    }
}

impl<const B: usize> FromIterator<u64> for PivotXorBasis<B> {
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = u64>,
    {
        let mut iter = iter.into_iter();
        let mut basis = Self::new();
        if B <= 32 && iter.size_hint().0 >= 6 {
            basis.insert_batch(&mut iter);
        }
        for x in iter {
            basis.insert(x);
        }
        basis
    }
}

impl<const B: usize> XorSpace for PivotXorBasis<B> {
    #[inline]
    fn echelon(&self) -> impl DoubleEndedIterator<Item = u64> {
        SetBits(self.pivots.reverse_bits()).map(|i| self.rows[63 - i])
    }

    fn pivot_mask(&self) -> u64 {
        self.pivots
    }

    fn min_xor(&self, mut xor: u64) -> u64 {
        let sparse_limit = if B == 64 {
            38
        } else {
            B.saturating_sub(11) * 3 / 5
        };
        if self.dimension() <= sparse_limit {
            for x in self.echelon() {
                xor = xor.min(xor ^ x);
            }
        } else {
            for &x in self.rows.iter().rev() {
                xor = xor.min(xor ^ x);
            }
        }
        xor
    }

    fn min_nonzero(&self, xor: u64) -> Option<u64> {
        if xor != 0 {
            let min = self.min_xor(xor);
            if min != 0 {
                return Some(min);
            }
        }
        self.rows
            .get(self.pivots.trailing_zeros() as usize)
            .copied()
    }

    fn canonical(&self) -> Vec<u64> {
        canonical(&self.rows, self.pivots)
    }
}

impl<const B: usize> PartialEq for PivotXorBasis<B> {
    fn eq(&self, other: &Self) -> bool {
        self.pivots == other.pivots && self.is_subset(other)
    }
}

impl<const B: usize> Eq for PivotXorBasis<B> {}

/// Maintains a maximum-weight basis of all inserted vectors, even for negative weights.
/// Values must fit in `B` bits. Use `XorBasis` when insertion order or coordinates must be preserved.
#[derive(Clone, Debug)]
pub struct WeightedXorBasis<W, const B: usize = 64> {
    rows: [u64; B],
    entries: [Option<(W, u64)>; B],
}

impl<W, const B: usize> Default for WeightedXorBasis<W, B> {
    fn default() -> Self {
        Self {
            rows: [0; B],
            entries: [const { None }; B],
        }
    }
}

impl<W, const B: usize> WeightedXorBasis<W, B> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn vectors(&self) -> impl Iterator<Item = (u64, &W)> {
        self.entries.iter().flatten().map(|(w, x)| (*x, w))
    }

    /// Returns the discarded vector and weight, possibly the inserted pair itself.
    pub fn insert(&mut self, x: u64, weight: W) -> Option<(u64, W)>
    where
        W: Ord,
    {
        let mut entry = Some((weight, x));
        // Break ties by the original value so exchanges keep a consistent
        // priority order even when an existing vector gains weight.
        insert_weighted(&mut self.rows, &mut self.entries, x, &mut entry);
        entry.map(|(w, x)| (x, w))
    }
}

impl<W, const B: usize> XorSpace for WeightedXorBasis<W, B> {
    #[inline]
    fn echelon(&self) -> impl DoubleEndedIterator<Item = u64> {
        self.rows.iter().rev().copied().filter(|&x| x != 0)
    }
}

/// Static range bases. Values must fit in `B` bits. Uses O(nB) space and build time
/// to answer online queries in O(B). The length must fit in a `u32`.
#[derive(Clone, Debug)]
pub struct RangeXorBasis<const B: usize = 64> {
    prefixes: Vec<([u64; B], [u32; B])>,
}

impl<const B: usize> FromIterator<u64> for RangeXorBasis<B> {
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = u64>,
    {
        assert!(B <= 64);
        let iter = iter.into_iter();
        let mut prefixes = Vec::with_capacity(iter.size_hint().0 + 1);
        prefixes.push(([0; B], [0; B]));
        for x in iter {
            let mut pos = u32::try_from(prefixes.len()).unwrap();
            prefixes.push(*prefixes.last().unwrap());
            let (rows, positions) = prefixes.last_mut().unwrap();
            insert_weighted(rows, positions, x, &mut pos);
        }
        Self { prefixes }
    }
}

impl<const B: usize> RangeXorBasis<B> {
    pub fn len(&self) -> usize {
        self.prefixes.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn query(&self, range: std::ops::Range<usize>) -> PivotXorBasis<B> {
        assert!(range.start <= range.end);
        let (rows, positions) = &self.prefixes[range.end];
        let rows = std::array::from_fn(|i| {
            if positions[i] > range.start as u32 {
                rows[i]
            } else {
                0
            }
        });
        let mut pivots = 0;
        for (i, &x) in rows.iter().enumerate() {
            pivots |= u64::from(x != 0) << i;
        }
        PivotXorBasis { rows, pivots }
    }
}

#[derive(Debug, Clone)]
struct Row<I> {
    value: u64,
    coord: u64,
    original: u64,
    index: I,
}

impl<I> XorBasisBase<I> {
    fn selected(&self, coord: u64) -> impl Iterator<Item = &Row<I>> {
        SetBits(coord).indices().map(|i| &self.rows[i])
    }

    fn insert_row(&mut self, x: u64, index: I) -> bool {
        if self.rows.len() == 64 {
            return false;
        }
        let (value, coord) = self.reduce(x);
        if value == 0 {
            return false;
        }
        self.rows.push(Row {
            value,
            coord: coord | (1 << self.dimension()),
            original: x,
            index,
        });
        true
    }
}

impl<const B: usize> PivotXorBasis<B> {
    fn insert_batch(&mut self, iter: &mut impl Iterator<Item = u64>) {
        // SAFETY: the dispatcher checks the required CPU features.
        crate::avx_helper!(@dispatch_avx2;
            unsafe { self.insert_batch_avx2(iter) },
            self.insert_batch_impl(iter)
        );
    }

    crate::avx_helper!(@versions _, insert_batch_avx2; (
        &mut self, iter: &mut impl Iterator<Item = u64>
    ) { self.insert_batch_impl(iter) });

    #[inline(always)]
    fn insert_batch_impl(&mut self, iter: &mut impl Iterator<Item = u64>) {
        let mut work = [0u32; 32];
        let mut n = 0;
        for x in iter.take(B) {
            work[n] = u32::try_from(x).unwrap();
            n += 1;
        }
        for i in 0..n {
            let p = work[i];
            if p != 0 {
                let j = p.ilog2() as usize;
                self.rows[j] = p.into();
                self.pivots |= 1 << j;
                for x in &mut work {
                    *x = (*x).min(*x ^ p);
                }
            }
        }
    }
}

// After every exchange, rows with weight at least w span exactly the inputs
// with weight at least w. For prefixes the weight is the one-based position.
fn insert_weighted<W>(rows: &mut [u64], weights: &mut [W], mut x: u64, weight: &mut W)
where
    W: Ord,
{
    while x != 0 {
        let i = x.ilog2() as usize;
        if rows[i] == 0 {
            rows[i] = x;
            std::mem::swap(&mut weights[i], weight);
            return;
        }
        if *weight > weights[i] {
            std::mem::swap(&mut weights[i], weight);
            std::mem::swap(&mut rows[i], &mut x);
        }
        x ^= rows[i];
    }
}

fn project<T, const N: usize>(
    a: &impl XorSpace,
    b: &impl XorSpace,
    work: [T; N],
    cast: impl Fn(u64) -> T,
    projected: &mut [u64; 64],
) where
    T: Copy + Ord + std::ops::BitXor<Output = T> + Into<u64>,
{
    // SAFETY: the dispatcher checks the required CPU features.
    crate::avx_helper!(@dispatch simd_backend, SimdBackend;
        unsafe { project_avx512(a, b, work, cast, projected) },
        unsafe { project_avx2(a, b, work, cast, projected) },
        project_impl(a, b, work, cast, projected)
    )
}

crate::avx_helper!(@versions project_avx512, project_avx2; <T, const N: usize>(
    a: &impl XorSpace,
    b: &impl XorSpace,
    work: [T; N],
    cast: impl Fn(u64) -> T,
    projected: &mut [u64; 64],
) where
    T: Copy + Ord + std::ops::BitXor<Output = T> + Into<u64>,
{
    project_impl(a, b, work, cast, projected)
});

// Keep 32-byte vector loads and stores from straddling a page boundary.
#[repr(align(32))]
struct Aligned<T>(T);

// Reducing all vectors by the same pivot lets the compiler use packed XOR and min.
#[inline(always)]
fn project_impl<T, const N: usize>(
    a: &impl XorSpace,
    b: &impl XorSpace,
    mut work: [T; N],
    cast: impl Fn(u64) -> T,
    projected: &mut [u64; 64],
) where
    T: Copy + Ord + std::ops::BitXor<Output = T> + Into<u64>,
{
    let work = if N == 64 {
        &mut Aligned(work).0
    } else {
        &mut work
    };
    for (x, y) in work.iter_mut().zip(b.echelon()) {
        *x = cast(y);
    }
    for p in a.echelon().map(cast) {
        for x in work.iter_mut() {
            *x = (*x).min(*x ^ p);
        }
    }
    for (x, y) in projected.iter_mut().zip(*work) {
        *x = y.into();
    }
}

fn canonical(rows: &[u64], pivots: u64) -> Vec<u64> {
    let d = pivots.count_ones() as usize;
    let mut result = Vec::with_capacity(d);
    if d <= 26 {
        for i in SetBits(pivots) {
            let mut x = rows[i];
            for &p in &result {
                x = x.min(x ^ p);
            }
            result.push(x);
        }
    } else {
        // SAFETY: the dispatcher checks the required CPU features.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { canonical_avx512(rows, pivots, &mut result) },
            unsafe { canonical_avx2(rows, pivots, &mut result) },
            canonical_dense(rows, pivots, &mut result)
        );
    }
    result
}

crate::avx_helper!(@versions canonical_avx512, canonical_avx2; (
    rows: &[u64], pivots: u64, result: &mut Vec<u64>
) { canonical_dense(rows, pivots, result) });

#[inline(always)]
fn canonical_dense(rows: &[u64], pivots: u64, result: &mut Vec<u64>) {
    let d = pivots.count_ones() as usize;
    let work = &mut Aligned([0; 64]).0;
    for (x, i) in work.iter_mut().zip(SetBits(pivots)) {
        *x = rows[i];
    }
    for i in 0..d {
        let p = work[i];
        result.push(p);
        // Completed rows can be overwritten to keep the sweep a multiple of four.
        for x in &mut work[i / 4 * 4..d.next_multiple_of(4)] {
            *x = (*x).min(*x ^ p);
        }
    }
}

fn bounds<R>(range: R) -> (Option<u64>, Option<u64>)
where
    R: RangeBounds<u64>,
{
    (
        range.start_bound_included_checked(),
        range.end_bound_excluded_checked(),
    )
}

struct XorRange<'a, S> {
    space: &'a S,
    xor: u64,
    start: Option<u64>,
    end: Option<u64>,
    front: Option<(u64, u64)>,
    back: Option<(u64, u64)>,
    step: u64,
}

impl<S> Iterator for XorRange<'_, S>
where
    S: XorSpace,
{
    type Item = u64;

    #[inline]
    fn next(&mut self) -> Option<u64> {
        let x = next_value(
            self.space,
            self.start.take()?,
            self.xor,
            &mut self.front,
            &mut self.step,
        )?;
        if self.end.is_some_and(|end| x >= end) {
            return None;
        }
        self.start = x.checked_add(1);
        Some(x)
    }
}

impl<S> DoubleEndedIterator for XorRange<'_, S>
where
    S: XorSpace,
{
    #[inline]
    fn next_back(&mut self) -> Option<u64> {
        let start = self.start?;
        // Bitwise complement reverses the order and turns the upper bound into a lower bound.
        let x = !next_value(
            self.space,
            self.end.map_or(Some(0), |v| (!v).checked_add(1))?,
            !self.xor,
            &mut self.back,
            &mut self.step,
        )?;
        if x < start {
            self.start = None;
            return None;
        }
        self.end = Some(x);
        Some(x)
    }
}

#[inline]
fn next_value<S>(
    space: &S,
    start: u64,
    xor: u64,
    state: &mut Option<(u64, u64)>,
    step: &mut u64,
) -> Option<u64>
where
    S: XorSpace,
{
    if space.dimension() == 64 {
        return Some(start);
    }
    // After the first gap, the pivot bits form a binary counter in either direction.
    if let Some((prev, mask)) = state {
        let before = *prev;
        *prev = (before | !*mask).checked_add(1)?;
        // Without a carry, only the lowest pivot changes.
        if before & *mask & mask.wrapping_neg() == 0 {
            if *step == 0 {
                *step = space.min_nonzero(0)?;
            }
            return Some((start - 1) ^ *step);
        }
        return Some(*prev ^ space.min_xor(xor ^ *prev));
    }
    let diff = space.min_xor(xor ^ start);
    if diff == 0 {
        return Some(start);
    }
    let low = u64::MAX >> diff.leading_zeros();
    let pivots = space.pivot_mask();
    let mask = pivots & !low;
    // Keep the higher pivot digits, carrying to the next block if necessary.
    let digits = if start ^ diff < start {
        (start | !mask).checked_add(1)?
    } else {
        start & mask
    };
    *state = Some((digits, pivots));
    Some(digits ^ space.min_xor(xor ^ digits))
}

struct SetBits(u64);

impl SetBits {
    #[inline]
    fn pop_lowest(&mut self) -> usize {
        let i = self.0.trailing_zeros();
        self.0 &= self.0 - 1;
        i as usize
    }

    // A counted loop lets Vec collect exactly this many elements without capacity checks.
    fn indices(mut self) -> impl Iterator<Item = usize> {
        (0..self.0.count_ones() as usize).map(move |_| self.pop_lowest())
    }
}

impl Iterator for SetBits {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        (self.0 != 0).then(|| self.pop_lowest())
    }
}

impl DoubleEndedIterator for SetBits {
    fn next_back(&mut self) -> Option<Self::Item> {
        let i = self.0.checked_ilog2()?;
        self.0 ^= 1 << i;
        Some(i as usize)
    }
}

fn deposit(k: u64, mask: u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("bmi2") {
        // SAFETY: BMI2 was detected above.
        return unsafe { bmi2::deposit(k, mask) };
    }
    deposit_scalar(k, mask)
}

fn deposit_scalar(k: u64, mask: u64) -> u64 {
    let mut digits = 0;
    for (j, i) in SetBits(mask).enumerate() {
        digits |= ((k >> j) & 1) << i;
    }
    digits
}

fn extract(v: u64, mask: u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("bmi2") {
        // SAFETY: BMI2 was detected above.
        return unsafe { bmi2::extract(v, mask) };
    }
    extract_scalar(v, mask)
}

fn extract_scalar(v: u64, mask: u64) -> u64 {
    let mut k = 0;
    for (j, i) in SetBits(mask).enumerate() {
        k |= ((v >> i) & 1) << j;
    }
    k
}

#[cfg(target_arch = "x86_64")]
mod bmi2 {
    use std::arch::x86_64::{_pdep_u64, _pext_u64};

    #[target_feature(enable = "bmi2")]
    pub fn deposit(k: u64, mask: u64) -> u64 {
        _pdep_u64(k, mask)
    }

    #[target_feature(enable = "bmi2")]
    pub fn extract(v: u64, mask: u64) -> u64 {
        _pext_u64(v, mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rand,
        tools::{Xorshift, testutil::exhaustive_sequences},
    };

    fn consistables(b: &[u64]) -> std::collections::HashSet<u64> {
        assert!(b.len() <= 20);
        (0..1 << b.len())
            .map(|i| {
                b.iter()
                    .enumerate()
                    .map(|(j, &b)| if i & (1 << j) != 0 { b } else { 0 })
                    .fold(0, std::ops::BitXor::bitxor)
            })
            .collect()
    }

    fn spaces() -> Vec<(XorBasis, std::collections::HashSet<u64>)> {
        exhaustive_sequences(0..16, 0..=2)
            .map(|a| (a.iter().copied().collect(), consistables(&a)))
            .collect()
    }

    fn vectors(rng: &mut Xorshift, n: usize, width: usize) -> impl Iterator<Item = u64> {
        let mask = ((1u128 << width) - 1) as u64;
        // Multiplication breaks the F2-linearity of consecutive Xorshift outputs.
        rng.random_iter(0u64..)
            .take(n)
            .map(move |x| x.wrapping_mul(0xa7af6e7b6b9ba455) & mask)
    }

    fn check_order(b: &impl XorSpace, xor: u64, values: &[u64]) {
        use std::ops::Bound::{Excluded, Included, Unbounded};
        assert_eq!(b.min_xor(xor), values[0]);
        assert_eq!(b.max_xor(xor), *values.last().unwrap());
        assert_eq!(b.min_nonzero(xor), values.iter().copied().find(|&x| x != 0));
        let mex = (0..).find(|i| !values.contains(i)).unwrap();
        assert_eq!(b.mex(xor), u128::from(mex));
        for (k, &v) in values.iter().enumerate() {
            assert_eq!(b.kth(k as u128, xor), Some(v));
        }
        assert_eq!(b.kth(values.len() as u128, xor), None);
        for v in (0..=16).chain([u64::MAX]) {
            let l = values.partition_point(|&x| x < v);
            let r = values.partition_point(|&x| x <= v);
            assert_eq!(b.rank(v, xor), l as u128);
            assert_eq!(b.range(v.., xor).next(), values.get(l).copied());
            assert_eq!(
                b.range((Excluded(v), Unbounded), xor).next(),
                values.get(r).copied()
            );
            assert_eq!(b.range(..v, xor).next_back(), values[..l].last().copied());
            assert_eq!(b.count_range(v..=v, xor), (r - l) as u128);
            assert_eq!(b.count_range(..v, xor), l as u128);
        }
        for start in [
            Unbounded,
            Included(3),
            Excluded(7),
            Included(u64::MAX),
            Excluded(u64::MAX),
        ] {
            for end in [
                Unbounded,
                Included(9),
                Excluded(4),
                Included(u64::MAX),
                Excluded(u64::MAX),
            ] {
                let bounds = (start, end);
                let expected = values.iter().copied().filter(|x| bounds.contains(x));
                assert_eq!(b.count_range(bounds, xor), expected.clone().count() as u128);
                assert!(b.range(bounds, xor).eq(expected.clone()));
                assert!(b.range(bounds, xor).rev().eq(expected.clone().rev()));
                let mut actual = b.range(bounds, xor);
                let mut expected = expected;
                for i in 0..=values.len() {
                    if i % 3 == 0 {
                        assert_eq!(actual.next(), expected.next());
                    } else {
                        assert_eq!(actual.next_back(), expected.next_back());
                    }
                }
                assert_eq!(actual.next(), None);
                assert_eq!(actual.next_back(), None);
            }
        }
    }

    #[test]
    fn test_xor_basis() {
        let mut rng = Xorshift::default();
        const Q: usize = 200;

        for _ in 0..Q {
            let mut basis = XorBasis::new();
            for x in rng.random_iter(0u64..).take(Q) {
                if let Some(b) = basis.basis(x) {
                    assert_eq!(x, b.into_iter().fold(0, std::ops::BitXor::bitxor));
                }
                basis.insert(x);
            }
        }
    }

    #[test]
    fn test_xor_basis_find() {
        let mut rng = Xorshift::default();
        const Q: usize = 100;
        const L: usize = 12;

        for _ in 0..Q {
            rand!(rng, k: 0usize..=L + 2, b: [0u64..1 << L; k]);
            let cons = consistables(&b);
            let mut basis = XorBasis::new();
            let mut added = Vec::new();
            for x in b {
                if basis.insert(x) {
                    added.push(x);
                }
            }
            assert!(basis.vectors().eq(added.iter().copied()));
            for x in 0u64..1 << L {
                assert_eq!(cons.contains(&x), basis.find(x).is_some());
                let decomposition = basis.basis(x);
                assert_eq!(decomposition.is_some(), cons.contains(&x));
                if let Some(parts) = decomposition {
                    assert!(parts.iter().all(|x| added.contains(x)));
                    assert_eq!(parts.into_iter().fold(0, std::ops::BitXor::bitxor), x);
                }
            }
        }
    }

    #[test]
    fn test_affine_order() {
        let n = 1u128 << 64;
        let b: XorBasis = (0..64).map(|i| 1 << i).collect();
        assert_eq!(b.count_range(.., 37), n);
        assert_eq!(b.mex(37), n);
        assert_eq!(b.kth(n - 1, 37), Some(u64::MAX));
        assert_eq!(b.kth(n, 0), None);
        let narrow: PivotXorBasis<32> = b.vectors().take(32).collect();
        assert_eq!(narrow.mex(0), 1 << 32);
        assert_eq!(narrow.mex(1 << 32), 0);
        let low: XorBasis = b.vectors().take(63).collect();
        assert_eq!(low.mex(0), n / 2);
        for a in exhaustive_sequences(0..16, 0..=3).filter(|a| a.windows(2).all(|w| w[0] < w[1])) {
            let b: XorBasis = a.iter().copied().collect();
            let p: PivotXorBasis = b.vectors().collect();
            let span = consistables(&a);
            for xor in (0..16).chain([u64::MAX]) {
                let mut values: Vec<_> = span.iter().map(|x| x ^ xor).collect();
                values.sort_unstable();
                check_order(&b, xor, &values);
                check_order(&p, xor, &values);
            }
        }
        let mut rng = Xorshift::default();
        for n in 0..=64 {
            for _ in 0..56 {
                let a: XorBasis = vectors(&mut rng, n, 64).collect();
                let p: PivotXorBasis = a.vectors().collect();
                let x = rng.random(0u64..);
                assert_eq!(p.max_xor(x), a.max_xor(x));
                assert_eq!(p.rank(x, !x), a.rank(x, !x));
                assert_eq!(p.mex(x), a.mex(x));
                if n <= 32 {
                    let a: XorBasis = vectors(&mut rng, n, 32).collect();
                    let narrow: PivotXorBasis<32> = a.vectors().collect();
                    assert_eq!(narrow.rank(x, !x), a.rank(x, !x));
                    assert_eq!(narrow.min_nonzero(x), a.min_nonzero(x));
                }
                let start = p.rank(x, !x);
                let expected = (start..).take(32).map_while(|i| a.kth(i, !x));
                assert!(p.range(x.., !x).take(32).eq(expected));
                let expected = (0..start).rev().take(32).map(|i| a.kth(i, !x).unwrap());
                assert!(p.range(..x, !x).rev().take(32).eq(expected));
            }
        }
    }

    #[test]
    fn test_coordinates_and_undo() {
        let mut full: UndoableXorBasis = (0..64).map(|i| 1 << i).collect();
        assert_eq!(full.combine(u64::MAX), u64::MAX);
        assert!(!full.insert(u64::MAX));
        assert_eq!(full.history_len(), 65);
        full.rollback(63);
        assert_eq!(full.dimension(), 63);
        full.rollback(0);
        assert_eq!(full.dimension(), 0);
        assert!(full.insert(1 << 63 | 1));
        for a in exhaustive_sequences(0..8, 0..=5) {
            let mut b: UndoableXorBasis = a.iter().copied().collect();
            b.rollback(a.len() + 1);
            for i in (0..=a.len()).rev() {
                assert_eq!(b.history_len(), i);
                for x in 0..8 {
                    let (r, c) = b.reduce(x);
                    assert_eq!(r, b.min_xor(x));
                    assert_eq!(b.combine(c), x ^ r);
                    let indices = b.indices(x);
                    assert_eq!(indices.is_some(), r == 0);
                    if let Some(indices) = indices {
                        assert!(indices.iter().all(|&j| j < i));
                        assert_eq!(indices.iter().fold(0, |v, &j| v ^ a[j]), x);
                    }
                }
                b.undo();
            }
            assert_eq!(b.history_len(), 0);
        }
    }

    #[test]
    fn test_subset() {
        let spaces = spaces();
        for (s, a) in &spaces {
            let p: PivotXorBasis = s.vectors().collect();
            for (t, b) in &spaces {
                let q: PivotXorBasis = t.vectors().collect();
                assert_eq!(p == q, a == b);
                assert_eq!(s == t, a == b);
                assert_eq!(s.is_subset(t), a.is_subset(b));
                assert_eq!(p.is_subset(&q), a.is_subset(b));
            }
        }
        let mut rng = Xorshift::default();
        for n in 0..=64 {
            for _ in 0..256 {
                let b: XorBasis = vectors(&mut rng, n, 64).collect();
                let p: PivotXorBasis = b.vectors().collect();
                let x = rng.random(0u64..);
                let mut other = p.clone();
                other.insert(x);
                assert!(p.is_subset(&other));
                let i = rng.random(0..=n);
                let near: PivotXorBasis = p
                    .echelon()
                    .enumerate()
                    .filter_map(|(j, y)| (j != i).then_some(y))
                    .chain([x])
                    .collect();
                assert_eq!(near.is_subset(&p), b.contains(x));
            }
        }
    }

    #[test]
    fn test_orthogonal_complement() {
        for (s, a) in spaces() {
            let orthogonal = s.orthogonal_complement(4);
            assert_eq!(orthogonal.len() + s.dimension(), 4);
            let p: PivotXorBasis = s.vectors().collect();
            let complement = consistables(&orthogonal);
            assert_eq!(consistables(&p.orthogonal_complement(4)), complement);
            for x in 0..16 {
                assert_eq!(
                    complement.contains(&x),
                    a.iter().all(|v| (x & v).count_ones() % 2 == 0)
                );
            }
        }
        let mut rng = Xorshift::default();
        for width in [32, 64] {
            for n in 0..=width {
                for _ in 0..960 {
                    let s: XorBasis = vectors(&mut rng, n, width).collect();
                    let complement: PivotXorBasis =
                        s.orthogonal_complement(width).into_iter().collect();
                    assert_eq!(s.dimension() + complement.dimension(), width);
                    for x in s.vectors() {
                        assert!(complement.echelon().all(|y| (x & y).count_ones() % 2 == 0));
                    }
                }
            }
        }
    }

    #[test]
    fn test_merge() {
        let spaces = spaces();
        for (s, a) in &spaces {
            for (t, b) in &spaces {
                let mut sum = s.clone();
                sum.merge(t);
                let mut p: PivotXorBasis<4> = s.vectors().collect();
                p.merge(&t.vectors().collect());
                assert_eq!(p.dimension(), sum.dimension());
                assert!(p.is_subset(&sum));
                assert!(
                    sum.vectors()
                        .all(|x| s.vectors().chain(t.vectors()).any(|y| x == y))
                );
                assert_eq!(
                    consistables(&sum.vectors().collect::<Vec<_>>()),
                    a.iter()
                        .flat_map(|x| b.iter().map(move |y| x ^ y))
                        .collect()
                );
            }
        }
        let mut rng = Xorshift::default();
        for _ in 0..4 {
            for n in 0..=64 {
                for m in 0..=64 {
                    let mut sum: XorBasis = vectors(&mut rng, n, 64).collect();
                    let other: XorBasis = vectors(&mut rng, m, 64).collect();
                    let mut merged: PivotXorBasis = sum.vectors().collect();
                    merged.merge(&other.vectors().collect());
                    sum.merge(&other);
                    assert_eq!(merged.dimension(), sum.dimension());
                    assert!(merged.is_subset(&sum));
                }
            }
        }
    }

    #[test]
    fn test_canonical() {
        let mut rng = Xorshift::default();
        for n in 0..=64 {
            for _ in 0..512 {
                let b: XorBasis = vectors(&mut rng, n, 64).collect();
                let p: PivotXorBasis = b.echelon().rev().collect();
                let rows = b.canonical();
                assert_eq!(rows, p.canonical());
                assert_eq!(rows.len(), b.dimension());
                assert!(rows.windows(2).all(|w| w[0] < w[1]));
                for &x in &rows {
                    assert_eq!(b.combine(b.find(x).unwrap()), x);
                    let pivot = 1 << x.ilog2();
                    assert_eq!(rows.iter().filter(|&&y| y & pivot != 0).count(), 1);
                }
            }
        }
    }

    #[test]
    fn test_from_iter() {
        let mut rng = Xorshift::default();
        for n in 0..=65 {
            for _ in 0..448 {
                let input: Vec<_> = [0, 1, 1]
                    .into_iter()
                    .chain(vectors(&mut rng, n, 32))
                    .collect();
                let mut expected = XorBasis::new();
                let mut single = PivotXorBasis::<32>::new();
                for &x in &input {
                    let inserted = !expected.contains(x);
                    assert_eq!(expected.insert(x), inserted);
                    assert_eq!(single.insert(x), inserted);
                }
                let narrow: PivotXorBasis<32> = input.into_iter().collect();
                assert_eq!(narrow.dimension(), expected.dimension());
                assert_eq!(narrow.canonical(), expected.canonical());
            }
        }
        let p: XorBasis = [1; 64].into_iter().chain([2]).collect();
        assert_eq!(p.dimension(), 2);
        let wide: PivotXorBasis<33> = (27..33).map(|i| 1 << i).collect();
        assert_eq!(wide.dimension(), 6);
    }

    #[test]
    fn test_intersection() {
        let mut rng = Xorshift::default();
        for (left, width) in [(32, 32), (33, 33), (64, 64), (32, 64)] {
            for n in 0..=left {
                for m in [0, 1, 4, 5, 16, 17, width / 2, width - 1, width] {
                    for _ in 0..6 {
                        let a: XorBasis = vectors(&mut rng, n, left).collect();
                        let b: XorBasis = vectors(&mut rng, m, width).collect();
                        let p: PivotXorBasis = a.vectors().collect();
                        let q: PivotXorBasis = b.vectors().collect();
                        let mut sum = a.clone();
                        sum.merge(&b);
                        for result in [p.intersection(&q), a.intersection(&b), p.intersection(&b)] {
                            assert_eq!(
                                result.len() + sum.dimension(),
                                a.dimension() + b.dimension()
                            );
                            let mut space = XorBasis::new();
                            for x in result {
                                assert!(a.contains(x) && b.contains(x) && space.insert(x));
                            }
                        }
                    }
                }
            }
        }
        let a: XorBasis = (0..7).map(|i| 1 << i).chain([1 << 40]).collect();
        let b: XorBasis = [1 << 7, 1, 2, 4, 8, 16].into_iter().collect();
        assert_eq!(a.intersection(&b).len(), 5);
    }

    #[test]
    fn test_bit_permutations() {
        let mut rng = Xorshift::default();
        for (mask, x) in rng.random_iter((0u64.., 0u64..)).take(64) {
            assert_eq!(deposit(x, mask), deposit_scalar(x, mask));
            assert_eq!(extract(x, mask), extract_scalar(x, mask));
        }
    }

    #[test]
    fn test_range_basis() {
        for a in exhaustive_sequences(0..8, 0..=4) {
            let ranges: RangeXorBasis<3> = a.iter().copied().collect();
            assert_eq!(ranges.len(), a.len());
            assert_eq!(ranges.is_empty(), a.is_empty());
            let wide: RangeXorBasis = a.iter().map(|x| x << 61).collect();
            for r in 0..=a.len() {
                for l in 0..=r {
                    let basis = ranges.query(l..r);
                    let values = consistables(&a[l..r]);
                    assert_eq!(1 << basis.dimension(), values.len());
                    assert_eq!(
                        basis.min_nonzero(0),
                        values.iter().copied().filter(|&x| x != 0).min()
                    );
                    let wide = wide.query(l..r);
                    assert_eq!(wide.dimension(), basis.dimension());
                    for x in 0..8 {
                        assert_eq!(wide.contains(x << 61), values.contains(&x));
                        assert_eq!(basis.contains(x), values.contains(&x));
                    }
                }
            }
        }
    }

    #[test]
    fn test_weighted_basis() {
        let mut rng = Xorshift::default();
        for n in 0..=9 {
            for _ in 0..192 {
                let mut b = WeightedXorBasis::<_, 4>::new();
                let mut wide: WeightedXorBasis<_> = WeightedXorBasis::new();
                let mut selected = Vec::new();
                let mut a = Vec::new();
                for _ in 0..n {
                    let x = rng.random(0u64..16);
                    let w = rng.random(-3i32..=3);
                    a.push((x, w));
                    selected.push((x, w));
                    let discarded = b.insert(x, w);
                    assert_eq!(
                        wide.insert(x << 60, w),
                        discarded.map(|(y, w)| (y << 60, w))
                    );
                    if let Some(e) = discarded {
                        selected.swap_remove(selected.iter().position(|&p| p == e).unwrap());
                    }
                }
                selected.sort_unstable();
                let mut actual: Vec<_> = b.vectors().map(|(x, &w)| (x, w)).collect();
                actual.sort_unstable();
                assert_eq!(actual, selected);
                let values: Vec<_> = actual.iter().map(|e| e.0).collect();
                let span = consistables(&values);
                assert_eq!(span.len(), 1 << actual.len());
                for x in 0..16 {
                    assert_eq!(b.contains(x), span.contains(&x));
                    assert_eq!(b.max_xor(x), span.iter().map(|v| v ^ x).max().unwrap());
                    assert_eq!(
                        b.rank(x, 0),
                        span.iter().filter(|&&v| v < x).count() as u128
                    );
                }
                let best = (0..1usize << n)
                    .filter_map(|mask| {
                        let mut values = Vec::new();
                        let mut sum = 0;
                        for (i, &(x, w)) in a.iter().enumerate() {
                            if mask >> i & 1 != 0 {
                                values.push(x);
                                sum += w;
                            }
                        }
                        (consistables(&values).len() == 1 << values.len())
                            .then_some((values.len(), sum))
                    })
                    .max()
                    .unwrap();
                assert_eq!((b.dimension(), actual.iter().map(|e| e.1).sum()), best);
            }
        }
    }
}
