use super::BitSet;
#[cfg(target_arch = "x86_64")]
use super::{SimdBackend, simd_backend};
use std::{
    borrow::Cow,
    ops::{BitXorAssign, Index, IndexMut, Mul},
};

/// A matrix over GF(2), stored as packed rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitMatrix {
    pub shape: (usize, usize),
    pub data: Vec<BitSet>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitMatrixSolution {
    pub particular: BitSet,
    pub basis: Vec<BitSet>,
}

impl BitMatrix {
    pub fn zeros(shape: (usize, usize)) -> Self {
        Self {
            shape,
            data: vec![BitSet::new(shape.1); shape.0],
        }
    }

    pub fn from_vec(data: Vec<BitSet>) -> Self {
        let shape = (data.len(), data.first().map_or(0, BitSet::len));
        assert!(data.iter().all(|row| row.len() == shape.1));
        Self { shape, data }
    }

    pub fn new_with(shape: (usize, usize), mut f: impl FnMut(usize, usize) -> bool) -> Self {
        let mut a = Self::zeros(shape);
        for (i, row) in a.data.iter_mut().enumerate() {
            for (w, word) in row.words_mut().iter_mut().enumerate() {
                for j in w * 64..shape.1.min((w + 1) * 64) {
                    *word |= u64::from(f(i, j)) << (j & 63);
                }
            }
        }
        a
    }

    pub fn eye(shape: (usize, usize)) -> Self {
        let mut a = Self::zeros(shape);
        for i in 0..shape.0.min(shape.1) {
            a[i].set(i, true);
        }
        a
    }

    pub fn transpose(&self) -> Self {
        let mut a = Self::zeros((self.shape.1, self.shape.0));
        for (i, row) in self.data.iter().enumerate() {
            for j in row.iter_ones() {
                a[j].set(i, true);
            }
        }
        a
    }

    /// Replaces the matrix with reduced row echelon form and returns its pivot columns.
    pub fn row_reduction(&mut self) -> Vec<usize> {
        self.eliminate(self.shape.1, true, false)
    }

    /// Replaces the matrix with row echelon form and returns its rank.
    pub fn rank(&mut self) -> usize {
        self.eliminate(self.shape.1, false, false).len()
    }

    /// Computes the determinant in place. The matrix must be square.
    pub fn determinant(&mut self) -> bool {
        assert_eq!(self.shape.0, self.shape.1);
        self.eliminate(self.shape.1, false, true).len() == self.shape.0
    }

    /// Returns the inverse, or `None` if singular. The matrix must be square.
    /// Use `into_inverse` to reuse the rows when the original matrix is no longer needed.
    pub fn inverse(&self) -> Option<Self> {
        Self::invert(Cow::Borrowed(self))
    }

    /// Consumes the matrix and returns its inverse, or `None` if singular.
    pub fn into_inverse(self) -> Option<Self> {
        Self::invert(Cow::Owned(self))
    }

    /// Returns a particular solution and a basis of the kernel, or `None` if inconsistent.
    /// `b.len()` must equal the number of rows.
    pub fn solve_system_of_linear_equations(&self, b: &BitSet) -> Option<BitMatrixSolution> {
        let (n, m) = self.shape;
        assert_eq!(b.len(), n);
        let mut a = Self::zeros((n, m + 1));
        for i in 0..n {
            a[i].words_mut()[..self[i].words().len()].copy_from_slice(self[i].words());
            a[i].set(m, b.get(i));
        }
        let pivots = a.eliminate(m, true, false);
        if a.data[pivots.len()..].iter().any(|row| row.get(m)) {
            return None;
        }
        let mut particular = BitSet::new(m);
        let mut free = BitSet::ones(m);
        for (i, &c) in pivots.iter().enumerate() {
            particular.set(c, a[i].get(m));
            free.set(c, false);
        }
        let mut basis = Vec::with_capacity(m - pivots.len());
        for c in free.iter_ones() {
            let mut row = BitSet::new(m);
            row.set(c, true);
            let words = row.words_mut();
            for (&p, pivot) in pivots.iter().zip(&a.data) {
                words[p / 64] |= u64::from(pivot.get(c)) << (p & 63);
            }
            basis.push(row);
        }
        Some(BitMatrixSolution { particular, basis })
    }

    pub fn pow(self, n: usize) -> Self {
        self.power::<false>(n)
    }

    /// Multiplies by a column vector over GF(2).
    pub fn apply(&self, v: &BitSet) -> BitSet {
        assert_eq!(self.shape.1, v.len());
        // SAFETY: the dispatcher checks the required CPU features.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { self.apply_avx512(v) },
            unsafe { self.apply_avx2(v) },
            self.apply_impl(v)
        )
    }

    /// Boolean product with OR as addition. Use `*` for addition modulo two.
    pub fn mul_bool(&self, rhs: &Self) -> Self {
        Self::product::<true>(Cow::Borrowed(self), rhs)
    }

    /// Boolean power. For an adjacency matrix the entries indicate walks of exactly `n` edges.
    /// Include self-loops to test reachability in at most `n` steps.
    pub fn pow_bool(self, n: usize) -> Self {
        self.power::<true>(n)
    }

    fn eliminate(&mut self, cols: usize, full: bool, require_full_rank: bool) -> Vec<usize> {
        // SAFETY: the dispatcher checks the required CPU features.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { self.eliminate_avx512::<LARGE_GROUPS>(cols, full, require_full_rank) },
            unsafe { self.eliminate_avx2::<SMALL_GROUPS>(cols, full, require_full_rank) },
            self.eliminate_impl::<1, SMALL_GROUPS>(cols, full, require_full_rank)
        )
    }

    // Inlined into each target-feature entry point to vectorize the row operations.
    #[inline(always)]
    fn eliminate_impl<const BATCH: usize, const GROUPS: usize>(
        &mut self,
        cols: usize,
        full: bool,
        require_full_rank: bool,
    ) -> Vec<usize> {
        let n = self.shape.0;
        if cols == 0 {
            return Vec::new();
        }
        // A square inverse overwrites each completed panel. Augmented rows
        // already have separate space for the inverse on the right.
        let inverse = full && require_full_rank && self.shape.1 == cols;
        if self.shape.1 <= 64 && !inverse {
            let mask = u64::MAX >> (64 - cols);
            let mut basis = [0u64; 64];
            let mut used = 0_u64;
            let mut rank = 0;
            for i in 0..n {
                let mut x = if rank == self.shape.1 {
                    0
                } else {
                    self[i].words()[0]
                };
                while x & mask != 0 {
                    let c = x.trailing_zeros() as usize;
                    if basis[c] == 0 {
                        basis[c] = x;
                        used |= 1 << c;
                        self.data.swap(rank, i);
                        rank += 1;
                        break;
                    }
                    x ^= basis[c];
                }
                if x & mask == 0 {
                    self[i].words_mut()[0] = x;
                }
            }
            if full {
                for i in (0..cols).rev() {
                    let mut x = basis[i] & basis[i].wrapping_sub(1) & mask;
                    while x != 0 {
                        basis[i] ^= basis[x.trailing_zeros() as usize];
                        x &= x - 1;
                    }
                }
            }
            let mut pivots = Vec::with_capacity(rank);
            while used != 0 {
                let i = used.trailing_zeros() as usize;
                self[pivots.len()].words_mut()[0] = basis[i];
                pivots.push(i);
                used &= used - 1;
            }
            return pivots;
        }
        if n < 32 || (!full && n <= 40) {
            let mut pivots = Vec::with_capacity(n.min(cols));
            let mut c = 0;
            while c < cols {
                let r = pivots.len();
                if r == n {
                    break;
                }
                let Some(p) = (r..n).find(|&i| self[i].get(c)) else {
                    if require_full_rank {
                        return pivots;
                    }
                    c = self.next_column(r, c + 1, cols);
                    continue;
                };
                self.data.swap(r, p);
                let (upper, lower) = self.data.split_at_mut(r);
                let (pivot, lower) = lower.split_first_mut().unwrap();
                let word = c / 64;
                let pivot = &pivot.words()[word..];
                for row in lower
                    .iter_mut()
                    .chain(upper.iter_mut().take(if full { r } else { 0 }))
                {
                    let dst = &mut row.words_mut()[word..];
                    if dst[0] >> (c & 63) & 1 != 0 {
                        add::<false>(dst, pivot);
                    }
                }
                pivots.push(c);
                c += 1;
            }
            return pivots;
        }
        let wide = !full && n <= 512 && cols >= 6 * n;
        // Eliminating a shared leading coefficient preserves the two-coefficient bound.
        let sparse = if full && require_full_rank {
            !inverse
        } else {
            // The sparse path needs a basis indexed by every column.
            (!wide || cols <= n * 128) && self.is_sparse(cols)
        };
        if sparse {
            return self.eliminate_sparse(cols, full, require_full_rank);
        }
        if wide {
            return self.eliminate_wide();
        }
        let mut pivots = Vec::with_capacity(n.min(cols));
        let mut swaps = Vec::new();
        let width = self.shape.1.div_ceil(64);
        let mut data = vec![Strip::default(); n * width.div_ceil(LANES)];
        for (j, part) in data.chunks_exact_mut(n).enumerate() {
            let start = j * LANES;
            let end = width.min(start + LANES);
            for (v, row) in part.iter_mut().zip(&self.data) {
                v.0[..end - start].copy_from_slice(&row.words()[start..end]);
            }
        }
        let mut table = vec![Strip::default(); ENTRIES];
        let table: &mut [Strip; ENTRIES] = table.as_mut_slice().try_into().unwrap();
        let mut keys = vec![0; n];
        let mut small = vec![[0u64; 256]; 8];
        let small: &mut [[u64; 256]; 8] = small.as_mut_slice().try_into().unwrap();
        // The first table can be reused without overwriting another group's zero entry.
        let first_bits = if n <= SMALL_ROWS {
            64 / GROUPS
        } else {
            64 / LARGE_GROUPS
        };
        let mut src = [Strip::default(); 64];
        for word in 0..cols.div_ceil(64) {
            let first = pivots.len();
            let strip = word / LANES;
            let lane = word % LANES;
            // factors[c] expresses the basis row starting at c in the selected rows.
            // Keep independent rows in their original slots when forming the inverse.
            let mut basis = [0_u64; 64];
            let mut factors = [0_u64; 64];
            let mask = u64::MAX >> (64 - (cols - word * 64).min(64));
            let mut missing = mask;
            for i in first..n {
                let mut x = data[strip * n + i].0[lane] & mask;
                let slot = if inverse && i - first < 64 {
                    i - first
                } else {
                    missing.trailing_zeros() as usize
                };
                let mut f = 1_u64 << slot;
                while x != 0 {
                    let c = x.trailing_zeros() as usize;
                    if basis[c] == 0 {
                        basis[c] = x;
                        factors[c] = f;
                        missing ^= 1 << slot;
                        if i != first + slot {
                            for part in data.chunks_exact_mut(n) {
                                part.swap(i, first + slot);
                            }
                            if inverse {
                                swaps.push((i, first + slot));
                            }
                        }
                        break;
                    }
                    x ^= basis[c];
                    f ^= factors[c];
                }
                if missing == 0 {
                    break;
                }
            }
            if missing != 0 && require_full_rank {
                return pivots;
            }
            if missing == mask {
                continue;
            }
            // Eliminating the higher pivots gives the map from pivot bits to row coefficients.
            for c in (0..64).rev() {
                let mut x = basis[c] & basis[c].wrapping_sub(1);
                while x != 0 {
                    factors[c] ^= factors[x.trailing_zeros() as usize];
                    x &= x - 1;
                }
            }

            for (tab, group) in small.iter_mut().zip(factors.as_chunks::<8>().0) {
                for (bit, &value) in group.iter().enumerate() {
                    for i in 0..1 << bit {
                        tab[i + (1 << bit)] = tab[i] ^ value;
                    }
                }
            }
            let start = if full { 0 } else { first };
            for (key, row) in keys[start..].iter_mut().zip(&data[strip * n + start..]) {
                let x = row.0[lane];
                *key = 0;
                for (j, tab) in small.iter().enumerate() {
                    *key ^= tab[(x >> (8 * j) & 255) as usize];
                }
            }
            for (c, &f) in factors.iter().enumerate() {
                if f != 0 {
                    keys[pivots.len()] = f;
                    pivots.push(64 * word + c);
                }
            }
            let rank = pivots.len();
            for part in data[if inverse { 0 } else { strip * n }..].chunks_exact_mut(n) {
                src[..rank - first].copy_from_slice(&part[first..rank]);
                part[first..rank].fill(Strip::default());
                let src = &src[..rank - first];
                let dst = &mut part[start..];
                let keys = &keys[start..];
                if src.len() <= first_bits {
                    add_table_rows::<false, 1, 1>(table, src, keys, dst);
                } else if n <= SMALL_ROWS {
                    add_table_rows::<false, GROUPS, BATCH>(table, src, keys, dst);
                } else {
                    add_table_rows::<false, LARGE_GROUPS, BATCH>(table, src, keys, dst);
                }
            }
            if inverse {
                for (row, &key) in data[strip * n..].iter_mut().zip(&keys) {
                    row.0[lane] = key;
                }
            }
            if rank == n {
                break;
            }
        }
        for (j, part) in data.chunks_exact(n).enumerate() {
            let start = j * LANES;
            let end = width.min(start + LANES);
            for (v, row) in part.iter().zip(&mut self.data) {
                row.words_mut()[start..end].copy_from_slice(&v.0[..end - start]);
            }
        }
        // (PA)^(-1) = A^(-1) P^(-1). Undo the swaps on columns, in reverse order.
        if !swaps.is_empty() {
            const SWAP_ROWS: usize = 64;
            let mut words = vec![[0u64; SWAP_ROWS]; width];
            for rows in self.data.chunks_mut(SWAP_ROWS) {
                for (lane, row) in rows.iter().enumerate() {
                    for (v, &word) in words.iter_mut().zip(row.words()) {
                        v[lane] = word;
                    }
                }
                for &(i, j) in swaps.iter().rev() {
                    // A swap brings a pivot from beyond the current 64-row panel.
                    let [x, y] = words.get_disjoint_mut([i / 64, j / 64]).unwrap();
                    for (x, y) in x.iter_mut().zip(y) {
                        let t = ((*x >> (i % 64)) ^ (*y >> (j % 64))) & 1;
                        *x ^= t << (i % 64);
                        *y ^= t << (j % 64);
                    }
                }
                for (lane, row) in rows.iter_mut().enumerate() {
                    for (word, v) in row.words_mut().iter_mut().zip(&words) {
                        *word = v[lane];
                    }
                }
            }
        }
        pivots
    }

    #[inline]
    fn next_column(&self, row: usize, start: usize, cols: usize) -> usize {
        let Some((head, rows)) = self.data[row..].split_first() else {
            return cols;
        };
        let mut mask = u64::MAX << (start & 63);
        for word in start / 64..cols.div_ceil(64) {
            let bits = rows
                .iter()
                .fold(head.words()[word], |x, row| x | row.words()[word])
                & mask;
            if bits != 0 {
                return (word * 64 + bits.trailing_zeros() as usize).min(cols);
            }
            mask = u64::MAX;
        }
        cols
    }

    #[inline(always)]
    fn eliminate_wide(&mut self) -> Vec<usize> {
        let (n, cols) = self.shape;
        let mut pivots = Vec::with_capacity(n);
        let mut table = vec![BitSet::new(cols); 16];
        let mut start = 0;
        while start < cols {
            start = self.next_column(pivots.len(), start, cols);
            if start == cols {
                break;
            }
            let word = start / 64;
            let shift = start % 64;
            let end = (start + 4).min((word + 1) * 64).min(cols);
            let key = |row: &BitSet| (row.words()[word] >> shift) as usize & 15;
            // Each four-bit key tracks its remainder and the row sum removing its pivots.
            let mut remainder: [usize; 16] = std::array::from_fn(|i| i);
            let mut index = [0; 16];
            let mut size = 1;
            for c in start..end {
                let r = pivots.len();
                let bit = 1 << (c - start);
                let Some(p) = (r..n).find(|&i| remainder[key(&self[i])] & bit != 0) else {
                    continue;
                };
                self.data.swap(r, p);
                let k = key(&self[r]);
                let pivot = &mut self[r].words_mut()[word..];
                if index[k] != 0 {
                    add::<false>(pivot, &table[index[k]].words()[word..]);
                }
                pivots.push(c);
                if pivots.len() == n {
                    return pivots;
                }
                // The first entry stays zero.
                let (left, right) = table[..size * 2].split_at_mut(size);
                right[0].words_mut()[word..].copy_from_slice(pivot);
                for (src, dst) in left[1..].iter().zip(&mut right[1..]) {
                    let entries = dst.words_mut()[word..].iter_mut().zip(&src.words()[word..]);
                    for ((x, &y), &z) in entries.zip(pivot.iter()) {
                        *x = y ^ z;
                    }
                }
                let bits = remainder[k];
                for (next, pos) in remainder.iter_mut().zip(&mut index) {
                    if *next & bit != 0 {
                        *next ^= bits;
                        *pos += size;
                    }
                }
                size *= 2;
            }
            for row in &mut self.data[pivots.len()..] {
                let pos = index[key(row)];
                if pos != 0 {
                    add::<false>(&mut row.words_mut()[word..], &table[pos].words()[word..]);
                }
            }
            start = end;
        }
        pivots
    }

    #[inline(always)]
    fn eliminate_sparse(&mut self, cols: usize, full: bool, require_full_rank: bool) -> Vec<usize> {
        let n = self.shape.0;
        let mut basis = vec![n; cols];
        let mut pivots = Vec::new();
        for i in 0..n {
            loop {
                let Some(c) = self[i].iter_ones().next().filter(|&c| c < cols) else {
                    if require_full_rank {
                        return pivots;
                    }
                    break;
                };
                if basis[c] == n {
                    basis[c] = i;
                    pivots.push(c);
                    break;
                }
                // Shorten the chain of pivots before following it, including any augmented bits.
                self.reduce_second(basis[c], &basis);
                let (upper, lower) = self.data.split_at_mut(i);
                add::<false>(
                    &mut lower[0].words_mut()[c / 64..],
                    &upper[basis[c]].words()[c / 64..],
                );
            }
        }
        pivots.sort_unstable();
        self.data
            .sort_by_cached_key(|row| row.iter_ones().next().filter(|&c| c < cols).unwrap_or(cols));
        if full {
            for (i, &c) in pivots.iter().enumerate() {
                basis[c] = i;
            }
            for i in (0..pivots.len()).rev() {
                self.reduce_second(i, &basis);
            }
        }
        pivots
    }

    #[inline(always)]
    fn reduce_second(&mut self, row: usize, basis: &[usize]) {
        let next = self[row].iter_ones().nth(1);
        if let Some(c) = next
            && c < basis.len()
            && basis[c] != self.shape.0
        {
            let [dst, src] = self.data.get_disjoint_mut([row, basis[c]]).unwrap();
            add::<false>(&mut dst.words_mut()[c / 64..], &src.words()[c / 64..]);
        }
    }

    #[inline(always)]
    fn mul_impl<const OR: bool, const BATCH: usize, const GROUPS: usize>(
        lhs: Cow<'_, Self>,
        rhs: &Self,
    ) -> Self {
        let (n, m) = lhs.shape;
        let shape = (n, rhs.shape.1);
        // Compare individual row additions with setup and lookups per 64-column block.
        let blocks = m.div_ceil(64) as u64;
        let strips = shape.1.div_ceil(64 * LANES) as u64;
        let limit = 512 + 2 * m as u64 + (2 * blocks + strips + 2) * n as u64 / 2;
        let mut ones = 0;
        // The complement needs the sum of all m rows and a copy in each output row.
        let mut zeros = (m + n) as u64;
        if n as u64 * m as u64 > 2 * limit {
            for row in &lhs.data {
                let count: u64 = row.words().iter().map(|w| u64::from(w.count_ones())).sum();
                ones += count;
                zeros += m as u64 - count;
                if ones > limit && (OR || zeros >= limit / 8) {
                    break;
                }
            }
        }
        if ones <= limit {
            if m == shape.1
                && let Cow::Owned(mut a) = lhs
            {
                let mut temp = BitSet::new(m);
                for row in &mut a.data {
                    temp.reset();
                    rhs.multiply_row::<OR>(row, &mut temp);
                    std::mem::swap(row, &mut temp);
                }
                return a;
            }
            let mut result = Self::zeros(shape);
            for (a, c) in lhs.data.iter().zip(&mut result.data) {
                rhs.multiply_row::<OR>(a, c);
            }
            return result;
        }
        if !OR && zeros < limit / 8 {
            let mut result = Self::zeros(shape);
            let mut sum = BitSet::new(rhs.shape.1);
            for row in &rhs.data {
                add::<false>(sum.words_mut(), row.words());
            }
            for (a, c) in lhs.data.iter().zip(&mut result.data) {
                c.words_mut().copy_from_slice(sum.words());
                for (&word, rows) in a.words().iter().zip(rhs.data.chunks(64)) {
                    let mut bits = !word & (u64::MAX >> (64 - rows.len()));
                    while bits != 0 {
                        let j = bits.trailing_zeros() as usize;
                        add::<false>(c.words_mut(), rows[j].words());
                        bits &= bits - 1;
                    }
                }
            }
            return result;
        }
        let width = shape.1.div_ceil(64);
        // One extra cache line keeps adjacent columns from mapping to the same sets.
        let stride = n + 8;
        let mut keys = vec![0; stride * m.div_ceil(64)];
        for (i, row) in lhs.data.iter().enumerate() {
            for (column, &word) in keys.chunks_exact_mut(stride).zip(row.words()) {
                column[i] = word;
            }
        }
        let mut table = vec![Strip::default(); ENTRIES];
        let table: &mut [Strip; ENTRIES] = table.as_mut_slice().try_into().unwrap();
        let mut out = vec![Strip::default(); n];
        let mut result = match lhs {
            Cow::Owned(mut a) if m.div_ceil(512) == shape.1.div_ceil(512) => {
                if m != shape.1 {
                    a.shape = shape;
                    for row in &mut a.data {
                        row.resize(shape.1);
                    }
                }
                a
            }
            _ => Self::zeros(shape),
        };
        let mut src = [Strip::default(); 64];
        for start in (0..width).step_by(LANES) {
            let end = (start + LANES).min(width);
            for (k, rows) in keys.chunks_exact(stride).zip(rhs.data.chunks(64)) {
                for (v, b) in src.iter_mut().zip(rows) {
                    v.0[..end - start].copy_from_slice(&b.words()[start..end]);
                }
                let src = &src[..rows.len()];
                if n <= SMALL_ROWS {
                    add_table_rows::<OR, GROUPS, BATCH>(table, src, k, &mut out);
                } else if src.len() <= group::<LARGE_GROUPS>(PARTIAL_GROUPS).0 {
                    add_table_rows::<OR, PARTIAL_GROUPS, BATCH>(table, src, k, &mut out);
                } else {
                    add_table_rows::<OR, LARGE_GROUPS, BATCH>(table, src, k, &mut out);
                }
            }
            for (c, v) in result.data.iter_mut().zip(&mut out) {
                c.words_mut()[start..end].copy_from_slice(&v.0[..end - start]);
                *v = Strip::default();
            }
        }
        result
    }

    fn invert(matrix: Cow<'_, Self>) -> Option<Self> {
        let (n, m) = matrix.shape;
        assert_eq!(n, m);
        if n <= 32 {
            // The augmented row fits in one word.
            let mut rows = [0u64; 32];
            let rows = &mut rows[..n];
            for (i, row) in rows.iter_mut().enumerate() {
                *row = matrix[i].words()[0] | 1 << (n + i);
            }
            for c in 0..n {
                let p = (c..n).find(|&i| rows[i] >> c & 1 != 0)?;
                rows.swap(c, p);
                let pivot = rows[c];
                for x in rows.iter_mut() {
                    *x ^= pivot & 0u64.wrapping_sub(*x >> c & 1);
                }
                rows[c] = pivot;
            }
            let mut result = match matrix {
                Cow::Owned(a) => a,
                Cow::Borrowed(a) => Self::zeros(a.shape),
            };
            for (row, &x) in result.data.iter_mut().zip(rows.iter()) {
                row.words_mut()[0] = x >> n;
            }
            return Some(result);
        }
        let mut a = matrix.into_owned();
        let augment = a.is_sparse(n);
        if augment {
            a.shape.1 = 2 * n;
            for (i, row) in a.data.iter_mut().enumerate() {
                row.resize(2 * n);
                row.set(n + i, true);
            }
        }
        if a.eliminate(n, true, true).len() != n {
            return None;
        }
        if augment {
            a.shape.1 = n;
            for row in &mut a.data {
                *row >>= n;
                row.resize(n);
            }
        }
        Some(a)
    }

    fn power<const OR: bool>(mut self, mut n: usize) -> Self {
        assert_eq!(self.shape.0, self.shape.1);
        if n == 0 {
            return Self::eye(self.shape);
        }
        let mut result = None;
        while n > 1 {
            let square = Self::product::<OR>(Cow::Borrowed(&self), &self);
            if n & 1 != 0 {
                result = Some(match result {
                    Some(a) => Self::product::<OR>(Cow::Owned(a), &self),
                    None => self,
                });
            }
            self = square;
            n >>= 1;
        }
        match result {
            Some(a) => Self::product::<OR>(Cow::Owned(a), &self),
            None => self,
        }
    }

    fn product<const OR: bool>(lhs: Cow<'_, Self>, rhs: &Self) -> Self {
        assert_eq!(lhs.shape.1, rhs.shape.0);
        if rhs.shape.1 == 0 {
            return Self::zeros((lhs.shape.0, 0));
        }
        // SAFETY: the dispatcher checks the required CPU features.
        crate::avx_helper!(@dispatch simd_backend, SimdBackend;
            unsafe { Self::mul_avx512::<OR, LARGE_GROUPS>(lhs, rhs) },
            unsafe { Self::mul_avx2::<OR, SMALL_GROUPS>(lhs, rhs) },
            Self::mul_impl::<OR, 2, SMALL_GROUPS>(lhs, rhs)
        )
    }

    #[inline]
    fn is_sparse(&self, cols: usize) -> bool {
        self.data
            .iter()
            .all(|row| row.iter_ones().take_while(|&c| c < cols).take(3).count() <= 2)
    }

    #[inline(always)]
    fn multiply_row<const OR: bool>(&self, a: &BitSet, c: &mut BitSet) {
        if let ([key], [out]) = (a.words(), c.words_mut()) {
            let mut word = *key;
            let mut sum = 0;
            while word != 0 {
                let value = self[word.trailing_zeros() as usize].words()[0];
                sum = if OR { sum | value } else { sum ^ value };
                word &= word - 1;
            }
            *out = sum;
        } else {
            for j in a.iter_ones() {
                add::<OR>(c.words_mut(), self[j].words());
            }
        }
    }

    #[inline(always)]
    fn apply_impl(&self, v: &BitSet) -> BitSet {
        let mut out = BitSet::new(self.shape.0);
        for (i, row) in self.data.iter().enumerate() {
            let dot = row
                .words()
                .iter()
                .zip(v.words())
                .fold(0, |acc, (a, b)| acc ^ (a & b));
            out.set(i, dot.count_ones() & 1 != 0);
        }
        out
    }

    crate::avx_helper!(@versions eliminate_avx512, eliminate_avx2; <const GROUPS: usize>(
        &mut self,
        cols: usize,
        full: bool,
        require_full_rank: bool,
    ) -> Vec<usize> {
        self.eliminate_impl::<4, GROUPS>(cols, full, require_full_rank)
    });

    crate::avx_helper!(@versions mul_avx512, mul_avx2; <const OR: bool, const GROUPS: usize>(
        lhs: Cow<'_, Self>,
        rhs: &Self,
    ) -> Self {
        Self::mul_impl::<OR, 4, GROUPS>(lhs, rhs)
    });

    crate::avx_helper!(@versions apply_avx512, apply_avx2; (&self, v: &BitSet) -> BitSet {
        self.apply_impl(v)
    });
}

impl Index<usize> for BitMatrix {
    type Output = BitSet;
    fn index(&self, i: usize) -> &Self::Output {
        &self.data[i]
    }
}
impl IndexMut<usize> for BitMatrix {
    fn index_mut(&mut self, i: usize) -> &mut Self::Output {
        &mut self.data[i]
    }
}
impl BitXorAssign<&Self> for BitMatrix {
    fn bitxor_assign(&mut self, rhs: &Self) {
        assert_eq!(self.shape, rhs.shape);
        for (a, b) in self.data.iter_mut().zip(&rhs.data) {
            *a ^= b;
        }
    }
}
impl Mul<&BitMatrix> for &BitMatrix {
    type Output = BitMatrix;
    fn mul(self, rhs: &BitMatrix) -> BitMatrix {
        BitMatrix::product::<false>(Cow::Borrowed(self), rhs)
    }
}
impl Mul for BitMatrix {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        Self::product::<false>(Cow::Owned(self), &rhs)
    }
}

#[inline(always)]
fn add<const OR: bool>(dst: &mut [u64], src: &[u64]) {
    for i in 0..dst.len().min(src.len()) {
        if OR {
            dst[i] |= src[i];
        } else {
            dst[i] ^= src[i];
        }
    }
}

const LANES: usize = 8;
const SMALL_ROWS: usize = 320;
const SMALL_GROUPS: usize = 16;
const LARGE_GROUPS: usize = 10;
const PARTIAL_GROUPS: usize = 7;
// Six groups of six bits and four of seven cover a word.
const ENTRIES: usize = 6 * 64 + 4 * 128;

#[inline]
fn group<const GROUPS: usize>(g: usize) -> (usize, usize, usize) {
    if GROUPS == 1 {
        return (0, 6, 0);
    }
    // A short final block only needs the first few groups of a full word.
    let groups = GROUPS.max(LARGE_GROUPS);
    let first = (64 * g).div_ceil(groups);
    let bits = (64 * (g + 1)).div_ceil(groups) - first;
    let large = first - (64 / groups) * g;
    (first, bits, (1 << (64 / groups)) * (g + large))
}

#[derive(Clone, Copy, Default)]
#[repr(align(64))]
struct Strip([u64; LANES]);

#[inline(always)]
fn add_table_rows<const OR: bool, const GROUPS: usize, const BATCH: usize>(
    table: &mut [Strip; ENTRIES],
    src: &[Strip],
    keys: &[u64],
    out: &mut [Strip],
) {
    for g in 0..GROUPS {
        let (first, bits, base) = group::<GROUPS>(g);
        for bit in 0..bits {
            let Some(row) = src.get(first + bit) else {
                break;
            };
            let (left, right) = table[base..].split_at_mut(1 << bit);
            for (x, y) in right.iter_mut().zip(left) {
                *x = *y;
                add::<OR>(&mut x.0, &row.0);
            }
        }
    }
    let (keys, tail_keys) = keys[..out.len()].as_chunks();
    let (rows, tail) = out.as_chunks_mut();
    for (keys, rows) in keys.iter().zip(rows) {
        update_rows::<OR, GROUPS, BATCH>(table, keys, rows);
    }
    for (key, row) in tail_keys.iter().zip(tail) {
        update_rows::<OR, GROUPS, 1>(table, std::array::from_ref(key), std::array::from_mut(row));
    }
}

#[inline(always)]
fn update_rows<const OR: bool, const GROUPS: usize, const BATCH: usize>(
    table: &[Strip; ENTRIES],
    keys: &[u64; BATCH],
    rows: &mut [Strip; BATCH],
) {
    let mut values = *rows;
    for g in 0..GROUPS {
        let (first, bits, base) = group::<GROUPS>(g);
        let mask = (1 << bits) - 1;
        for (v, &key) in values.iter_mut().zip(keys) {
            add::<OR>(&mut v.0, &table[base + ((key >> first) as usize & mask)].0);
        }
    }
    *rows = values;
}

#[cfg(kani)]
mod verification {
    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn proof_next_column() {
        let words: [[u64; 2]; 3] = kani::any();
        let row: u8 = kani::any();
        let start: u8 = kani::any();
        let end: u8 = kani::any();
        kani::assume(row <= 3 && start <= end && end <= 128);
        let mut matrix = BitMatrix::zeros((3, 128));
        for (target, source) in matrix.data.iter_mut().zip(words) {
            target.words_mut().copy_from_slice(&source);
        }
        let actual = matrix.next_column(row as usize, start as usize, end as usize);
        let mut columns = 0u128;
        for source in &words[row as usize..] {
            columns |= source[0] as u128 | (source[1] as u128) << 64;
        }
        let lower = if start == 128 { 0 } else { u128::MAX << start };
        let upper = if end == 128 {
            u128::MAX
        } else {
            (1u128 << end) - 1
        };
        let present = columns & lower & upper;
        let expected = if present == 0 {
            end as usize
        } else {
            present.trailing_zeros() as usize
        };
        kani::assert(
            actual == expected,
            "For every three-row 128-column bit matrix and every row suffix and column interval, pivot scanning returns the first column containing a one, or the interval end if none exists",
        );
        kani::cover!(start == 63 && end == 65 && actual == 64);
        kani::cover!(row == 3 && start == 0 && end == 128);
        kani::cover!(start == end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use std::collections::BTreeSet;

    #[test]
    fn test_random_small_linear_algebra() {
        let mut rng = Xorshift::new_with_seed(918217);
        for _ in 0..256 {
            let n = rng.random(0..=8);
            let m = rng.random(0..=8);
            let density = rng.rand(1010);
            let rows: Vec<Vec<bool>> = (0..n)
                .map(|_| (0..m).map(|_| rng.rand(1009) < density).collect())
                .collect();
            let a = BitMatrix::new_with((n, m), |i, j| rows[i][j]);
            // Enumerate the image and every solution independently of elimination.
            let images: Vec<usize> = (0..1usize << m)
                .map(|x| {
                    rows.iter().enumerate().fold(0, |image, (i, row)| {
                        let bit = row
                            .iter()
                            .enumerate()
                            .fold(false, |v, (j, &b)| v ^ (b && x >> j & 1 != 0));
                        image | (usize::from(bit) << i)
                    })
                })
                .collect();
            let image: BTreeSet<_> = images.iter().copied().collect();
            let rank = image.len().ilog2() as usize;
            assert_eq!(a.clone().rank(), rank);
            if n == m {
                assert_eq!(a.clone().determinant(), rank == n);
                let inverse = a.inverse();
                assert_eq!(inverse.is_some(), rank == n);
                if let Some(inverse) = inverse {
                    assert_eq!(&a * &inverse, BitMatrix::eye((n, n)));
                    assert_eq!(&inverse * &a, BitMatrix::eye((n, n)));
                }
            }
            for b in 0..1usize << n {
                let rhs = (0..n).map(|i| b >> i & 1 != 0).collect();
                let solution = a.solve_system_of_linear_equations(&rhs);
                assert_eq!(solution.is_some(), image.contains(&b));
                if let Some(solution) = solution {
                    assert_eq!(solution.basis.len(), m - rank);
                    let solutions: BTreeSet<_> = (0..1 << solution.basis.len())
                        .map(|mask| {
                            let mut x = solution.particular.clone();
                            for (i, row) in solution.basis.iter().enumerate() {
                                if mask >> i & 1 != 0 {
                                    x ^= row;
                                }
                            }
                            x.iter_ones().map(|i| 1 << i).sum::<usize>()
                        })
                        .collect();
                    let expected: BTreeSet<_> = images
                        .iter()
                        .enumerate()
                        .filter_map(|(x, &y)| (y == b).then_some(x))
                        .collect();
                    assert_eq!(solutions, expected);
                }
            }
        }
    }

    #[test]
    fn test_random_rectangular_matrices() {
        let mut rng = Xorshift::new_with_seed(1234567);
        let boundaries = [
            (0, 3, 1),
            (1, 0, 1),
            (4, 7, 0),
            (80, 64, 64),
            (31, 577, 64),
            (31, 96, 64),
            (32, 96, 65),
            (40, 512, 65),
            (41, 513, 64),
            (321, 45, 65),
            (321, 46, 65),
            (320, 129, 512),
            (321, 129, 1025),
        ];
        // Rank 5 exposes entries left by one table to the 16-group layout; at rank 6 they cancel.
        let panels = [(320, 5), (321, 5), (321, 6), (321, 7)];
        let start = 172 + boundaries.len();
        for case in 0..start + panels.len() {
            let boundary = case >= 172;
            // Sample different scales and aspect ratios while bounding the Boolean oracle's cost.
            let (n, m, k) = match case {
                0..128 => (rng.random(0..=32), rng.random(0..=32), rng.random(0..=32)),
                128..160 => (rng.random(0..256), rng.random(0..256), rng.random(0..256)),
                160..172 => match case % 3 {
                    0 => (
                        rng.random(256..800),
                        rng.random(32..160),
                        rng.random(128..1600),
                    ),
                    1 => (
                        rng.random(32..160),
                        rng.random(256..1800),
                        rng.random(0..48),
                    ),
                    _ => (
                        rng.random(512..800),
                        rng.random(256..800),
                        rng.random(0..32),
                    ),
                },
                _ if case < start => boundaries[case - 172],
                _ => (panels[case - start].0, 96, 1),
            };
            let density = if boundary { 504 } else { rng.rand(1010) };
            let mut rows: Vec<Vec<bool>> = (0..n)
                .map(|_| (0..m).map(|_| rng.rand(1009) < density).collect())
                .collect();
            let kind = if boundary { 4 } else { rng.rand(5) };
            match kind {
                0 => {
                    let bound = rng.random(3..=4);
                    for row in &mut rows {
                        row.fill(false);
                        if m != 0 {
                            for _ in 0..rng.rand(bound) {
                                row[rng.random(0..m)] = true;
                            }
                        }
                    }
                }
                1 => {
                    let rank_bound = rng.random(0..=n.min(16));
                    for i in rank_bound..n {
                        rows[i] = if rank_bound == 0 {
                            vec![false; m]
                        } else {
                            let p = rng.random(0..rank_bound);
                            let q = rng.random(0..rank_bound);
                            rows[p].iter().zip(&rows[q]).map(|(x, y)| x ^ y).collect()
                        };
                    }
                }
                2 => {
                    let start = rng.random(0..=m);
                    let active: Vec<_> = (0..m).map(|j| j >= start && rng.rand(3) != 0).collect();
                    for row in &mut rows {
                        for (x, active) in row.iter_mut().zip(&active) {
                            *x &= active;
                        }
                    }
                }
                _ => {}
            }
            if case >= start {
                let rank = panels[case - start].1;
                for (i, row) in rows.iter_mut().enumerate() {
                    row.fill(false);
                    for k in i..32 {
                        row[if k < rank { k } else { 64 + k - rank }] = true;
                    }
                }
            }
            if (n, m) == (31, 577) {
                // The first pivot is in the last row and the next one is several words away.
                for row in &mut rows {
                    row[..575].fill(false);
                    row[575..].fill(true);
                }
                rows[30][0] = true;
            }
            let a = BitMatrix::new_with((n, m), |i, j| rows[i][j]);
            if n > 0 {
                assert_eq!(BitMatrix::from_vec(a.data.clone()), a);
            }
            assert_eq!(
                BitMatrix::eye((n, m)),
                BitMatrix::new_with((n, m), |i, j| i == j)
            );
            let density = rng.rand(1010);
            let right: Vec<Vec<bool>> = (0..m)
                .map(|_| (0..k).map(|_| rng.rand(1009) < density).collect())
                .collect();
            let b = BitMatrix::new_with((m, k), |i, j| right[i][j]);
            let mut expected = BitMatrix::zeros((n, k));
            for (row, result) in rows.iter().zip(&mut expected.data) {
                for (&bit, source) in row.iter().zip(&b.data) {
                    if bit {
                        *result ^= source;
                    }
                }
            }
            assert_eq!(&a * &b, expected, "case {case}, shape {:?}", (n, m, k));
            assert_eq!(a.clone() * b.clone(), expected, "case {case}");
            let complement = BitMatrix::new_with((n, m), |i, j| !rows[i][j]);
            let sum: Vec<_> = (0..k)
                .map(|j| right.iter().fold(false, |v, row| v ^ row[j]))
                .collect();
            let complement_expected =
                BitMatrix::new_with((n, k), |i, j| expected[i].get(j) ^ sum[j]);
            assert_eq!(&complement * &b, complement_expected, "case {case}");
            assert_eq!(
                a.transpose(),
                BitMatrix::new_with((m, n), |i, j| rows[j][i])
            );

            // Reduce two right-hand sides with the same independent Boolean operations:
            // one known to be consistent and one unrestricted random vector.
            let x: Vec<bool> = (0..m).map(|_| rng.rand(1009) < 504).collect();
            let rhs: Vec<[bool; 2]> = rows
                .iter()
                .map(|row| {
                    [
                        row.iter().zip(&x).fold(false, |v, (a, b)| v ^ (a & b)),
                        rng.rand(1009) < 504,
                    ]
                })
                .collect();
            let vector = x.into_iter().collect();
            assert_eq!(a.apply(&vector), rhs.iter().map(|r| r[0]).collect());
            let mut reduced_rows = rows.clone();
            for (row, rhs) in reduced_rows.iter_mut().zip(&rhs) {
                row.extend(rhs);
            }
            let mut pivots = Vec::new();
            for c in 0..m {
                let r = pivots.len();
                if let Some(p) = (r..n).find(|&i| reduced_rows[i][c]) {
                    reduced_rows.swap(r, p);
                    let pivot = reduced_rows[r].clone();
                    for (i, row) in reduced_rows.iter_mut().enumerate() {
                        if i != r && row[c] {
                            for (x, y) in row[c..].iter_mut().zip(&pivot[c..]) {
                                *x ^= y;
                            }
                        }
                    }
                    pivots.push(c);
                }
            }
            let rref = BitMatrix::new_with((n, m), |i, j| reduced_rows[i][j]);
            let mut reduced = a.clone();
            assert_eq!(reduced.row_reduction(), pivots, "case {case}");
            assert_eq!(reduced, rref, "case {case}");
            let mut echelon = a.clone();
            assert_eq!(echelon.rank(), pivots.len(), "case {case}");
            for (i, row) in echelon.data.iter().enumerate() {
                assert_eq!(
                    row.iter_ones().next(),
                    pivots.get(i).copied(),
                    "case {case}"
                );
            }
            assert_eq!(echelon.row_reduction(), pivots, "case {case}");
            assert_eq!(echelon, rref, "case {case}");
            let free: Vec<_> = (0..m).filter(|j| !pivots.contains(j)).collect();
            for t in 0..2 {
                let rhs_bits = rhs.iter().map(|b| b[t]).collect();
                let solution = a.solve_system_of_linear_equations(&rhs_bits);
                let consistent = reduced_rows[pivots.len()..].iter().all(|row| !row[m + t]);
                assert_eq!(solution.is_some(), consistent, "case {case}, rhs {t}");
                if let Some(solution) = solution {
                    assert_eq!(solution.particular.len(), m);
                    assert_eq!(solution.basis.len(), free.len());
                    for (row, rhs) in rows.iter().zip(&rhs) {
                        assert_eq!(
                            row.iter().enumerate().fold(false, |v, (j, &b)| {
                                v ^ (b && solution.particular.get(j))
                            }),
                            rhs[t]
                        );
                    }
                    for (i, vector) in solution.basis.iter().enumerate() {
                        assert_eq!(vector.len(), m);
                        for (j, &c) in free.iter().enumerate() {
                            assert_eq!(vector.get(c), i == j);
                        }
                        for (r, &c) in pivots.iter().enumerate() {
                            assert_eq!(vector.get(c), reduced_rows[r][free[i]]);
                        }
                    }
                }
            }
            #[cfg(target_arch = "x86_64")]
            {
                macro_rules! check {
                    ($mul:path, $eliminate:path) => {{
                        assert_eq!($mul(Cow::Borrowed(&a), &b), expected);
                        assert_eq!($mul(Cow::Borrowed(&complement), &b), complement_expected);
                        let mut reduced = a.clone();
                        assert_eq!($eliminate(&mut reduced, m, true, false), pivots);
                        assert_eq!(reduced, rref);
                        let mut echelon = a.clone();
                        assert_eq!($eliminate(&mut echelon, m, false, false), pivots);
                        echelon.row_reduction();
                        assert_eq!(echelon, rref);
                    }};
                }
                check!(
                    BitMatrix::mul_impl::<false, 2, SMALL_GROUPS>,
                    BitMatrix::eliminate_impl::<1, SMALL_GROUPS>
                );
                if is_x86_feature_detected!("avx2") {
                    // SAFETY: AVX2 support was checked above.
                    unsafe {
                        check!(
                            BitMatrix::mul_avx2::<false, SMALL_GROUPS>,
                            BitMatrix::eliminate_avx2::<SMALL_GROUPS>
                        )
                    };
                }
                if crate::tools::avx512_supported() {
                    // SAFETY: all required AVX-512 features were checked above.
                    unsafe {
                        check!(
                            BitMatrix::mul_avx512::<false, LARGE_GROUPS>,
                            BitMatrix::eliminate_avx512::<LARGE_GROUPS>
                        )
                    };
                }
            }
        }
        let mut dense = BitMatrix::from_vec(vec![BitSet::ones(1025); 768]);
        dense[0].set(0, false);
        dense[1].set(1024, false);
        assert_eq!(&dense * &BitMatrix::eye((1025, 1025)), dense);
    }

    #[test]
    fn test_random_square_matrices() {
        let mut rng = Xorshift::new_with_seed(7712389);
        let boundaries = [0, 1, 32, 33, 511, 512, 513];
        for case in 0..72 + boundaries.len() {
            let n = match case {
                0..64 => rng.random(0..160),
                64..72 => rng.random(256..1024),
                _ => boundaries[case - 72],
            };
            let mut a = BitMatrix::eye((n, n));
            let kind = if case < 72 { rng.rand(3) } else { 0 };
            match kind {
                0 => {
                    for i in 0..n {
                        for j in i + 1..n {
                            a[i].set(j, rng.rand(1009) < 504);
                        }
                    }
                }
                1 => {
                    for i in 1..n {
                        a[i].set(rng.random(0..i), true);
                    }
                }
                _ => {}
            }
            if case >= 64 && kind == 0 {
                // Later panels must swap rows and update the inverse stored in earlier panels.
                let mut lower = BitMatrix::eye((n, n));
                for i in 1..n {
                    lower[i].set(rng.random(0..i), true);
                }
                a = &lower * &a;
            }
            rng.shuffle(&mut a.data);
            let inv = a.inverse().unwrap();
            assert_eq!(a.clone().into_inverse().unwrap(), inv);
            assert!(inv.data.iter().all(|row| row.len() == n));
            #[cfg(target_arch = "x86_64")]
            if kind == 0 && n > 32 {
                let mut scalar = a.clone();
                assert_eq!(
                    scalar
                        .eliminate_impl::<1, SMALL_GROUPS>(n, true, true)
                        .len(),
                    n
                );
                assert_eq!(scalar, inv);
                if is_x86_feature_detected!("avx2") {
                    let mut reduced = a.clone();
                    // SAFETY: AVX2 support was checked above.
                    unsafe { reduced.eliminate_avx2::<SMALL_GROUPS>(n, true, true) };
                    assert_eq!(reduced, inv);
                }
                if crate::tools::avx512_supported() {
                    let mut reduced = a.clone();
                    // SAFETY: all required AVX-512 features were checked above.
                    unsafe { reduced.eliminate_avx512::<LARGE_GROUPS>(n, true, true) };
                    assert_eq!(reduced, inv);
                }
            }
            assert!(a.clone().determinant());
            let identity = BitMatrix::eye((n, n));
            assert_eq!(&a * &inv, identity);
            assert_eq!(&inv * &a, identity);
            let b: BitSet = (0..n).map(|_| rng.rand(1009) < 504).collect();
            let sol = a.solve_system_of_linear_equations(&b).unwrap();
            assert!(sol.basis.is_empty());
            for i in 0..n {
                assert_eq!(
                    (0..n).fold(false, |v, j| v ^ (a[i].get(j) && sol.particular.get(j))),
                    b.get(i)
                );
            }
            let exponent = rng.random(0..10);
            let mut power = identity;
            for _ in 0..exponent {
                power = &power * &a;
            }
            assert_eq!(a.clone().pow(exponent), power);
            let other = BitMatrix::new_with((n, n), |_, _| rng.rand(1009) < 504);
            let mut sum = a.clone();
            sum ^= &other;
            assert_eq!(
                sum,
                BitMatrix::new_with((n, n), |i, j| a[i].get(j) ^ other[i].get(j))
            );
            if n != 0 {
                let i = rng.random(0..n);
                if n > 1 && rng.rand(2) != 0 {
                    let j = (i + rng.random(1..n)) % n;
                    a.data[i] = a[j].clone();
                } else {
                    a[i].reset();
                }
                assert!(!a.clone().determinant());
                assert!(a.inverse().is_none());
                assert_eq!(a.rank(), n - 1);
            }
        }
    }

    #[test]
    fn test_boolean_product() {
        let mut rng = Xorshift::default();
        for (n, m, k) in [
            (0, 3, 1),
            (1, 0, 2),
            (4, 7, 0),
            (1, 1, 1),
            (320, 65, 512),
            (321, 65, 513),
            (768, 1025, 8),
        ] {
            for density in [53, 101] {
                let a = BitMatrix::new_with((n, m), |_, _| rng.rand(101) < density);
                let b = BitMatrix::new_with((m, k), |_, _| rng.rand(101) < 3);
                let expected =
                    BitMatrix::new_with((n, k), |i, j| (0..m).any(|p| a[i].get(p) && b[p].get(j)));
                assert_eq!(a.mul_bool(&b), expected);
                #[cfg(target_arch = "x86_64")]
                {
                    assert_eq!(
                        BitMatrix::mul_impl::<true, 2, SMALL_GROUPS>(Cow::Borrowed(&a), &b),
                        expected
                    );
                    if is_x86_feature_detected!("avx2") {
                        // SAFETY: AVX2 support was checked above.
                        let c = unsafe {
                            BitMatrix::mul_avx2::<true, SMALL_GROUPS>(Cow::Borrowed(&a), &b)
                        };
                        assert_eq!(c, expected);
                    }
                    if crate::tools::avx512_supported() {
                        // SAFETY: all required AVX-512 features were checked above.
                        let c = unsafe {
                            BitMatrix::mul_avx512::<true, LARGE_GROUPS>(Cow::Borrowed(&a), &b)
                        };
                        assert_eq!(c, expected);
                    }
                }
            }
        }
    }

    #[test]
    fn test_boolean_power() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 64, 321] {
            let a = BitMatrix::new_with((n, n), |_, _| rng.rand(n.max(1) as u64) < 3);
            let mut walks = BitMatrix::eye((n, n));
            assert_eq!(a.clone().pow_bool(0), walks);
            for len in 1..=9 {
                let mut next = BitMatrix::zeros((n, n));
                for (row, walk) in next.data.iter_mut().zip(&walks.data) {
                    for p in walk.iter_ones() {
                        *row |= &a[p];
                    }
                }
                walks = next;
                assert_eq!(a.clone().pow_bool(len), walks);
            }
        }
    }

    #[test]
    fn test_wide_rank() {
        let mut rng = Xorshift::default();
        for (n, cols) in [(128, 767), (128, 768), (512, 8192), (513, 4097)] {
            for rank in [17, n] {
                let pivot = |i: usize| match i {
                    0 => 5,
                    1 => 7,
                    2 => 63,
                    3 => 64,
                    4 => 128,
                    _ => cols - rank + i - 3 * 64 - 1,
                };
                let mut expected = BitMatrix::zeros((n, cols));
                for i in 0..rank {
                    expected[i].set(pivot(i), true);
                    expected[i].set(cols - 1, i % 2 == 1);
                }
                expected[0].set(6, true);
                expected[1].set(133, true);
                let mut a = expected.clone();
                for i in 0..n {
                    for row in &expected.data[..i.min(rank)] {
                        if rng.rand(2) != 0 {
                            a[i] ^= row;
                        }
                    }
                }
                rng.shuffle(&mut a.data);
                assert_eq!(a.rank(), rank);
                for (i, row) in a.data.iter().enumerate() {
                    assert_eq!(row.iter_ones().next(), (i < rank).then(|| pivot(i)));
                }
                assert_eq!(a.row_reduction(), (0..rank).map(pivot).collect::<Vec<_>>());
                assert_eq!(a, expected);
            }
        }
        for cols in [56 * 128, 56 * 128 + 1] {
            let mut a = BitMatrix::zeros((56, cols));
            a[0].set(cols - 2, true);
            a[1].set(cols - 1, true);
            a[55].set(0, true);
            assert_eq!(a.rank(), 3);
        }
    }
}
