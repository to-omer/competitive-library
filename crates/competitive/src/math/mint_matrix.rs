use super::{
    AddMulOperation, DotProduct, MInt, MIntConvert, MIntDotProduct, Matrix, MemorizedFactorial,
    One, Xorshift, Zero,
};

pub trait MIntMatrix<M>
where
    M: MIntDotProduct,
{
    /// det(self + other * x)
    fn determinant_linear(self, other: Self) -> Option<Vec<MInt<M>>>
    where
        M: MIntConvert<usize> + MIntConvert<u64>;

    /// Powers a matrix over a prime field by randomized Frobenius decomposition.
    /// Useful for large exponents when repeated matrix squaring is expensive.
    fn pow_frobenius(self, k: usize) -> Self
    where
        M: MIntConvert<u64>;

    /// Computes the determinant by row operations without division in the residue ring.
    /// Supports every positive modulus of the underlying integer type, including 1.
    fn determinant_arbitrary_mod(&mut self) -> MInt<M>
    where
        M: MIntConvert,
        M::Inner: std::ops::Div<Output = M::Inner>;
}

impl<M> MIntMatrix<M> for Matrix<AddMulOperation<MInt<M>>>
where
    M: MIntDotProduct,
{
    fn determinant_linear(mut self, other: Self) -> Option<Vec<MInt<M>>>
    where
        M: MIntConvert<usize> + MIntConvert<u64>,
    {
        let mut rng = Xorshift::new();
        let a = MInt::from(rng.rand64());
        let n = self.data.len();
        for i in 0..n {
            for j in 0..n {
                self[i][j] += other[i][j] * a;
            }
        }
        let mut f = other.determinant_linear_non_singular(self)?;
        f.reverse();
        Some(taylor_shift::<M>(f, -a))
    }

    fn pow_frobenius(self, k: usize) -> Self
    where
        M: MIntConvert<u64>,
    {
        assert_eq!(self.shape.0, self.shape.1);
        let delayed = Delayed::new::<M>().filter(|_| self.shape.0 >= 8);
        let a = if delayed.is_some() {
            self
        } else {
            self.transpose()
        };
        let mut rng = Xorshift::new();
        let f = loop {
            if let Some(f) = frobenius_decomposition(&a, &mut rng, delayed) {
                break f;
            }
        };
        let fk = f.pow(k, delayed);
        let n = f.t.shape.0;
        if f.blocks
            .iter()
            .map(|p| (p.0.len() - 1).pow(2))
            .sum::<usize>()
            * 4
            <= n * n
        {
            let mut ft = Matrix::zeros((n, n));
            let mut first = 0;
            for p in &f.blocks {
                let d = p.0.len() - 1;
                for i in first..first + d {
                    for j in first..first + d {
                        MInt::add_scaled_assign(&mut ft[i], &f.t[j], &fk[i][j]);
                    }
                }
                first += d;
            }
            &f.t_inv * &ft
        } else {
            &(&f.t_inv * &fk) * &f.t
        }
    }

    fn determinant_arbitrary_mod(&mut self) -> MInt<M>
    where
        M: MIntConvert,
        M::Inner: std::ops::Div<Output = M::Inner>,
    {
        assert_eq!(self.shape.0, self.shape.1);
        let mut det = MInt::one();
        for i in 0..self.shape.0 {
            let (pivot, rows) = self.data[i..].split_first_mut().unwrap();
            for row in rows {
                while !row[i].is_zero() {
                    if pivot[i].is_zero() {
                        std::mem::swap(pivot, row);
                        det = -det;
                        break;
                    }
                    let q = row[i].inner() / pivot[i].inner();
                    MInt::add_scaled_assign(&mut row[i..], &pivot[i..], &-MInt::new(q));
                    // A nonzero Euclidean remainder strictly decreases the pivot.
                    if !row[i].is_zero() {
                        std::mem::swap(pivot, row);
                        det = -det;
                    }
                }
            }
            det *= pivot[i];
            if det.is_zero() {
                break;
            }
        }
        det
    }
}

impl<M> Matrix<AddMulOperation<MInt<M>>>
where
    M: MIntDotProduct,
{
    fn determinant_linear_non_singular(mut self, mut other: Self) -> Option<Vec<MInt<M>>>
    where
        M: MIntDotProduct,
    {
        let n = self.data.len();
        let mut f = MInt::one();
        for d in 0..n {
            let i = other.data.iter().position(|other| !other[d].is_zero())?;
            if i != d {
                self.data.swap(i, d);
                other.data.swap(i, d);
                f = -f;
            }
            f *= other[d][d];
            let r = other[d][d].inv();
            for j in 0..n {
                self[d][j] *= r;
                other[d][j] *= r;
            }
            assert!(other[d][d].is_one());
            for i in d + 1..n {
                let a = other[i][d];
                for k in 0..n {
                    self[i][k] = self[i][k] - a * self[d][k];
                    other[i][k] = other[i][k] - a * other[d][k];
                }
            }
            for j in d + 1..n {
                let a = other[d][j];
                for k in 0..n {
                    self[k][j] = self[k][j] - a * self[k][d];
                    other[k][j] = other[k][j] - a * other[k][d];
                }
            }
        }
        for s in self.data.iter_mut() {
            for s in s.iter_mut() {
                *s = -*s;
            }
        }
        let mut p = self.characteristic_polynomial();
        for p in p.iter_mut() {
            *p *= f;
        }
        Some(p)
    }
}

// Factors are at most p, entries below p. For p <= 2^30 a batch adds at most
// 8*p*(p-1) < p*2^33. Reducing the high word keeps the initial value below
// p*2^33, so even the last addition fits in u64.
#[derive(Clone, Copy)]
struct Delayed {
    bound: u64,
}

impl Delayed {
    fn new<M>() -> Option<Self>
    where
        M: MIntDotProduct,
    {
        let (p, one, _, _) = MInt::<M>::residue_view(&[], &mut [])?;
        #[cfg(target_arch = "x86_64")]
        if !is_x86_feature_detected!("avx2") {
            return None;
        }
        (one == 1 && p <= 1 << 30).then_some(Self {
            bound: u64::from(p) << 33,
        })
    }

    fn raw<M>(row: &[MInt<M>]) -> &[u32]
    where
        M: MIntDotProduct,
    {
        MInt::residue_view(row, &mut []).unwrap().2
    }

    fn finish<M>(self, dst: &mut [MInt<M>], sums: &[u64])
    where
        M: MIntDotProduct,
    {
        let (p, _, _, output) = MInt::residue_view(&[], dst).unwrap();
        for (x, &y) in output.iter_mut().zip(sums) {
            *x = (y % u64::from(p)) as u32;
        }
    }

    #[inline]
    fn add<const N: usize>(self, sums: &mut [u64], terms: [(u32, &[u32]); N]) {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: new checks AVX2.
        unsafe {
            add_rows_avx2(sums, terms)
        }
        #[cfg(not(target_arch = "x86_64"))]
        add_rows(sums, terms)
    }

    #[inline]
    fn reduce(self, sums: &mut [u64]) {
        let bound = self.bound;
        #[cfg(target_arch = "x86_64")]
        let sums = {
            // SAFETY: new checks AVX2.
            unsafe { reduce_rows(sums, bound) }
        };
        for x in sums {
            *x = (*x).min(x.wrapping_sub(bound));
        }
    }

    fn combine<'a, M>(self, dst: &mut [MInt<M>], mut rows: impl Iterator<Item = (u32, &'a [u32])>)
    where
        M: MIntDotProduct,
    {
        let mut sums: Vec<_> = Self::raw(dst).iter().map(|&x| u64::from(x)).collect();
        let mut count = 0;
        loop {
            let mut group = [(0, &[][..]); 4];
            for i in 0..4 {
                let Some(term) = rows.next() else {
                    for &term in &group[..i] {
                        self.add(&mut sums, [term]);
                    }
                    self.finish(dst, &sums);
                    return;
                };
                group[i] = term;
            }
            self.add(&mut sums, group);
            count += 4;
            if count == 8 {
                self.reduce(&mut sums);
                count = 0;
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn add_rows_avx2<const N: usize>(sums: &mut [u64], terms: [(u32, &[u32]); N]) {
    add_rows(sums, terms);
}

#[inline(always)]
fn add_rows<const N: usize>(sums: &mut [u64], terms: [(u32, &[u32]); N]) {
    let n = sums.len();
    let rows = terms.map(|(_, row)| row[..n].as_chunks::<4>().0);
    let (dst, tail) = sums.as_chunks_mut::<4>();
    for j in 0..n / 4 {
        let mut block = dst[j];
        for i in 0..N {
            let row = &rows[i][j];
            for k in 0..4 {
                block[k] += u64::from(terms[i].0) * u64::from(row[k]);
            }
        }
        dst[j] = block;
    }
    for (factor, row) in terms {
        for (x, &y) in tail.iter_mut().zip(&row[n / 4 * 4..]) {
            *x += u64::from(factor) * u64::from(y);
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn reduce_rows(sums: &mut [u64], bound: u64) -> &mut [u64] {
    use std::arch::x86_64::*;
    let b = _mm256_set1_epi64x(bound as i64);
    let (chunks, tail) = sums.as_chunks_mut::<4>();
    for chunk in chunks {
        // SAFETY: each chunk spans one unaligned vector.
        unsafe {
            let ptr = chunk.as_mut_ptr().cast();
            let x = _mm256_loadu_si256(ptr);
            _mm256_storeu_si256(ptr, _mm256_min_epu32(x, _mm256_sub_epi32(x, b)));
        }
    }
    tail
}

struct EchelonRow<M>
where
    M: MIntDotProduct,
{
    pivot: usize,
    inv: MInt<M>,
    row: Vec<MInt<M>>,
}

struct Polynomial<M>(Vec<MInt<M>>)
where
    M: MIntDotProduct;

struct FrobeniusDecomposition<M>
where
    M: MIntDotProduct,
{
    t: Matrix<AddMulOperation<MInt<M>>>,
    t_inv: Matrix<AddMulOperation<MInt<M>>>,
    blocks: Vec<Polynomial<M>>,
}

impl<M> EchelonRow<M>
where
    M: MIntDotProduct,
{
    fn reduce(&self, row: &mut [MInt<M>]) {
        let a = -row[self.pivot] * self.inv;
        if a.is_zero() {
            return;
        }
        let end = self.row.len();
        MInt::add_scaled_assign(&mut row[self.pivot..end], &self.row[self.pivot..], &a);
    }
}

fn generate_frobenius_block<M>(
    a: &Matrix<AddMulOperation<MInt<M>>>,
    mut v: Vec<MInt<M>>,
    rows: &mut Vec<EchelonRow<M>>,
    t: &mut Vec<Vec<MInt<M>>>,
    delayed: Option<Delayed>,
) -> Polynomial<M>
where
    M: MIntDotProduct,
{
    let n = a.shape.0;
    loop {
        let mut row = vec![MInt::zero(); n + rows.len() + 1];
        let (x, c) = row.split_at_mut(n);
        x.copy_from_slice(&v);
        c[rows.len()] = MInt::one();
        if let Some(acc) = delayed {
            let mut sums: Vec<_> = Delayed::raw(&row).iter().map(|&x| u64::from(x)).collect();
            for (k, r) in rows.iter().enumerate() {
                let inv = Delayed::raw(std::slice::from_ref(&r.inv))[0];
                let (m, _, src, _) = MInt::residue_view(&r.row, &mut []).unwrap();
                let m = u64::from(m);
                let c = sums[r.pivot] % m * u64::from(inv) % m;
                let start = r.pivot / 8 * 8;
                acc.add(
                    &mut sums[start..src.len()],
                    [((m - c) as u32, &src[start..])],
                );
                if k % 8 == 7 {
                    acc.reduce(&mut sums);
                }
            }
            acc.finish(&mut row, &sums);
        } else {
            for r in rows.iter() {
                r.reduce(&mut row);
            }
        }
        if let Some(pivot) = row[..n].iter().position(|x| !x.is_zero()) {
            t.push(v);
            let u = t.last().unwrap();
            if let Some(acc) = delayed {
                v = vec![MInt::zero(); n];
                let terms = Delayed::raw(u)
                    .iter()
                    .zip(&a.data)
                    .map(|(&c, row)| (c, Delayed::raw(row)));
                acc.combine(&mut v, terms);
            } else {
                v = a.data.iter().map(|row| MInt::dot_product(u, row)).collect();
            }
            rows.push(EchelonRow {
                pivot,
                inv: row[pivot].inv(),
                row,
            });
        } else {
            let mut p = row.split_off(n);
            while p.last().is_some_and(|x| x.is_zero()) {
                p.pop();
            }
            return Polynomial(p);
        }
    }
}

impl<M> Polynomial<M>
where
    M: MIntDotProduct,
{
    fn square_mod(&mut self, p: &Self, delayed: Option<Delayed>, c: &mut Vec<MInt<M>>) {
        let d = p.0.len() - 1;
        if let Some(acc) = delayed {
            let mut sums = vec![0u64; 2 * d - 1];
            let (m, _, src, _) = MInt::residue_view(&self.0, &mut []).unwrap();
            for (i, &x) in src.iter().enumerate() {
                let f = (x + x).min((x + x).wrapping_sub(m));
                if f != 0 {
                    acc.add(&mut sums[i..2 * i], [(f, &src[..i])]);
                }
                sums[2 * i] += u64::from(x) * u64::from(x);
                if i % 8 == 7 {
                    acc.reduce(&mut sums);
                }
            }
            acc.reduce(&mut sums);
            let poly = &Delayed::raw(&p.0)[..d];
            for i in (0..d - 1).rev() {
                let f = m - (sums[i + d] % u64::from(m)) as u32;
                if f != m {
                    acc.add(&mut sums[i..i + d], [(f, poly)]);
                }
                if i % 8 == 0 {
                    acc.reduce(&mut sums);
                }
            }
            acc.finish(&mut self.0, &sums);
            return;
        }
        c.clear();
        c.resize(2 * d - 1, MInt::zero());
        for (i, &x) in self.0.iter().enumerate() {
            MInt::add_scaled_assign(&mut c[i..2 * i], &self.0[..i], &(x + x));
            c[2 * i] += x * x;
        }
        for i in (d..c.len()).rev() {
            let x = c[i];
            MInt::add_scaled_assign(&mut c[i - d..=i], &p.0, &-x);
        }
        c.truncate(d);
        std::mem::swap(c, &mut self.0);
    }

    fn x_pow_mod(&self, k: usize, delayed: Option<Delayed>) -> Self {
        let d = self.0.len() - 1;
        let mut r = Self(vec![MInt::zero(); d]);
        if self.0[1..d].iter().all(Zero::is_zero) {
            r.0[k % d] = (-self.0[0]).pow(k / d);
            return r;
        }
        let mut bits = 0;
        while k >> bits >= d {
            bits += 1;
        }
        r.0[k >> bits] = MInt::one();
        let delayed = delayed.filter(|_| d >= 5);
        let mut c = Vec::new();
        for bit in (0..bits).rev() {
            r.square_mod(self, delayed, &mut c);
            if k >> bit & 1 != 0 {
                let x = r.0[d - 1];
                for i in (1..d).rev() {
                    r.0[i] = r.0[i - 1] - x * self.0[i];
                }
                r.0[0] = -x * self.0[0];
            }
        }
        r
    }
}

fn frobenius_decomposition<M>(
    a: &Matrix<AddMulOperation<MInt<M>>>,
    rng: &mut Xorshift,
    delayed: Option<Delayed>,
) -> Option<FrobeniusDecomposition<M>>
where
    M: MIntDotProduct + MIntConvert<u64>,
{
    let n = a.shape.0;
    let mut rows = Vec::with_capacity(n);
    let mut t = Vec::with_capacity(n);
    let mut blocks: Vec<Polynomial<M>> = Vec::new();
    while rows.len() < n {
        let s = rows.len();
        // Xorshift is linear over F_2, so its low bits alone span at most 64 dimensions
        // modulo 2. The high half of an integer product is not linear.
        let v = (0..n)
            .map(|_| MInt::from(rng.rand64().wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32))
            .collect();
        let mut c = generate_frobenius_block(a, v, &mut rows, &mut t, delayed);
        if rows.len() == s {
            continue;
        }
        let p = Polynomial(c.0.split_off(s));
        let mut coefficients = c.0;
        if coefficients.iter().any(|x| !x.is_zero()) {
            let d = rows.len() - s;
            // Each earlier cyclic subspace has its own relation. Divide by the
            // new monic polynomial within each block, storing the quotient in place.
            let mut first = 0;
            for block in &blocks {
                let len = block.0.len() - 1;
                let part = &mut coefficients[first..first + len];
                for i in (d..len).rev() {
                    let q = part[i];
                    MInt::add_scaled_assign(&mut part[i - d..i], &p.0[..d], &-q);
                }
                if part[..d.min(len)].iter().any(|x| !x.is_zero()) {
                    return None;
                }
                part.rotate_left(d.min(len));
                first += len;
            }
            let mut shifts = Vec::with_capacity(d);
            for _ in 0..d {
                shifts.push(coefficients.clone());
                // Each quotient leaves its top d coefficients zero, so nothing
                // crosses into the next block or needs a reduction.
                coefficients.rotate_right(1);
            }
            let shifts: Matrix<AddMulOperation<MInt<M>>> = Matrix::from_vec(shifts);
            if d < 32 {
                let (previous, current) = t.split_at_mut(s);
                for (shift, row) in shifts.data.iter().zip(current) {
                    for (factor, source) in shift.iter().zip(previous.iter()) {
                        if !factor.is_zero() {
                            MInt::add_scaled_assign(row, source, factor);
                        }
                    }
                }
            } else {
                let previous = Matrix::from_vec(t[..s].to_vec());
                let correction = &shifts * &previous;
                for (row, correction) in t[s..].iter_mut().zip(&correction.data) {
                    for (x, &y) in row.iter_mut().zip(correction) {
                        *x += y;
                    }
                }
            }
            for row in &mut rows[s..] {
                // Keep the reduced vector fixed: T_new += S*T_old gives C_old -= C_new*S.
                let (previous, current) = row.row[n..].split_at_mut(s);
                for (&x, shift) in current.iter().zip(&shifts.data) {
                    MInt::add_scaled_assign(previous, shift, &-x);
                }
            }
        }
        blocks.push(p);
    }

    let mut t_inv = vec![vec![MInt::zero(); n]; n];
    for i in (0..n).rev() {
        let row = &rows[i];
        let mut c = row.row[n..].to_vec();
        c.resize(n, MInt::zero());
        for x in &mut c {
            *x *= row.inv;
        }
        let terms = rows[i + 1..]
            .iter()
            .map(|next| (-row.row[next.pivot] * row.inv, &t_inv[next.pivot]));
        if let Some(acc) = delayed {
            acc.combine(
                &mut c,
                terms.map(|(factor, src)| {
                    (
                        Delayed::raw(std::slice::from_ref(&factor))[0],
                        Delayed::raw(src),
                    )
                }),
            );
        } else {
            for (factor, src) in terms {
                if !factor.is_zero() {
                    MInt::add_scaled_assign(&mut c, src, &factor);
                }
            }
        }
        t_inv[row.pivot] = c;
    }
    Some(FrobeniusDecomposition {
        t: Matrix::from_vec(t),
        t_inv: Matrix::from_vec(t_inv),
        blocks,
    })
}

impl<M> FrobeniusDecomposition<M>
where
    M: MIntDotProduct,
{
    fn pow(&self, k: usize, delayed: Option<Delayed>) -> Matrix<AddMulOperation<MInt<M>>> {
        let n = self.t.shape.0;
        let mut a = vec![vec![MInt::zero(); n]; n];
        let mut s = 0;
        for p in &self.blocks {
            let d = p.0.len() - 1;
            if s > 0 && p.0 == self.blocks[0].0 {
                let (previous, current) = a.split_at_mut(s);
                for (row, source) in current[..d].iter_mut().zip(previous) {
                    row[s..s + d].copy_from_slice(&source[..d]);
                }
                s += d;
                continue;
            }
            let mut c = p.x_pow_mod(k, delayed).0;
            for row in &mut a[s..s + d] {
                row[s..s + d].copy_from_slice(&c);
                let x = c[d - 1];
                for i in (1..d).rev() {
                    c[i] = c[i - 1] - x * p.0[i];
                }
                c[0] = -x * p.0[0];
            }
            s += d;
        }
        Matrix::from_vec(a)
    }
}

fn taylor_shift<M>(f: Vec<MInt<M>>, a: MInt<M>) -> Vec<MInt<M>>
where
    M: MIntConvert<usize>,
{
    let n = f.len();
    if n == 0 {
        return f;
    }
    let mf = MemorizedFactorial::new(n);
    let mut res = vec![MInt::<M>::zero(); n];
    let mut apow = vec![MInt::<M>::one(); n];
    for i in 1..n {
        apow[i] = apow[i - 1] * a;
    }
    for j in 0..n {
        if f[j].is_zero() {
            continue;
        }
        for k in 0..=j {
            res[k] += f[j] * apow[j - k] * mf.combination(j, k);
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        math::Fps998244353,
        num::{
            mint_basic::{DynMIntU32, DynModuloU32},
            montgomery::MInt998244353,
        },
        rand,
    };

    #[test]
    fn test_determinant_linear() {
        let mut rng = Xorshift::default();
        for _ in 0..100 {
            rand!(rng, n: 1..30, m0: [[0..998244353; n]; n], m1: [[0..998244353; n]; n]);
            let m0 = Matrix::<AddMulOperation<_>>::from_vec(m0)
                .map::<AddMulOperation<MInt998244353>, _>(|&x| MInt998244353::new(x));
            let m1 = Matrix::<AddMulOperation<_>>::from_vec(m1)
                .map::<AddMulOperation<MInt998244353>, _>(|&x| MInt998244353::new(x));
            let f = m0.clone().determinant_linear(m1.clone()).unwrap();

            let d: Vec<_> = (0..=n)
                .map(|k| {
                    let mut mat = Matrix::<AddMulOperation<_>>::new_with((n, n), |i, j| {
                        m0[i][j] + m1[i][j] * MInt998244353::from(k)
                    });
                    mat.determinant()
                })
                .collect();
            let (x, y): (Vec<_>, Vec<_>) = (0..=n).map(|k| (MInt998244353::from(k), d[k])).unzip();
            let g = Fps998244353::interpolate(&x, &y).data;
            assert_eq!(f, g);
        }
    }

    #[test]
    fn test_pow_frobenius() {
        let mut rng = Xorshift::default();
        // Two nilpotent blocks force the matrix correction for the second block.
        let a = Matrix::<AddMulOperation<MInt998244353>>::new_with((66, 66), |i, j| {
            MInt::from(usize::from(j == i + 1 && j != 34))
        });
        assert_eq!(a.clone().pow(17), a.pow_frobenius(17));
        DynMIntU32::set_mod(2);
        // The low bits of Xorshift span only 64 dimensions modulo 2.
        let eye = Matrix::<AddMulOperation<DynMIntU32>>::eye((65, 65));
        assert_eq!(eye.clone().pow_frobenius(3), eye);
        // The new block is often longer than an earlier block with no relation to it.
        let a = Matrix::<AddMulOperation<DynMIntU32>>::new_with((8, 8), |i, j| {
            DynMIntU32::new(u32::from(j == i + 1 && i != 2 && i < 4))
        });
        for _ in 0..128 {
            assert_eq!(a.clone().pow(2), a.clone().pow_frobenius(2));
        }
        for (p, n) in [(2, 8), (3, 8), (5, 3)] {
            DynMIntU32::set_mod(p);
            for _ in 0..128 {
                let a = Matrix::<AddMulOperation<DynMIntU32>>::new_with((n, n), |_, _| {
                    DynMIntU32::new(rng.random(..p))
                });
                let k = rng.random(1..=1024);
                assert_eq!(a.clone().pow(k), a.pow_frobenius(k));
            }
        }
        for iteration in 0..32 {
            let (n, k) = if iteration < 2 {
                (rng.random(64..100), rng.random(0..1 << 12))
            } else {
                (rng.random(0..30), rng.random(0..1_000_000_000))
            };
            // Delayed reduction supports moduli up to 2^30.
            DynMIntU32::set_mod([1_073_741_789, 2_147_483_647][iteration % 2]);
            let matrix =
                Matrix::<AddMulOperation<DynMIntU32>>::new_with((n, n), |_, _| rng.random(..));
            assert_eq!(matrix.clone().pow(k), matrix.pow_frobenius(k));

            let scalar: DynMIntU32 = rng.random(..);
            let matrix: Matrix<AddMulOperation<DynMIntU32>> =
                Matrix::new_with((n, n), |i, j| if i == j { scalar } else { MInt::zero() });
            assert_eq!(matrix.clone().pow(k), matrix.pow_frobenius(k));

            let mut matrix: Matrix<AddMulOperation<DynMIntU32>> =
                Matrix::new_with((n, n), |i, j| {
                    if i == j {
                        scalar
                    } else if i + 1 == j && rng.gen_bool(0.8) {
                        MInt::one()
                    } else {
                        MInt::zero()
                    }
                });
            if n >= 2 {
                for _ in 0..4 * n {
                    let i = rng.random(..n);
                    let j = (i + rng.random(1..n)) % n;
                    let factor: DynMIntU32 = rng.random(..);
                    for k in 0..n {
                        let x = factor * matrix[j][k];
                        matrix[i][k] += x;
                    }
                    for row in &mut matrix.data {
                        let x = factor * row[i];
                        row[j] -= x;
                    }
                }
            }
            assert_eq!(matrix.clone().pow(k), matrix.pow_frobenius(k));
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_determinant_arbitrary_mod() {
        let mut rng = Xorshift::default();
        for p in [1, 2, 4, 9, 12, 1 << 30, 1 << 31, (1 << 31) + 1, u32::MAX] {
            DynMIntU32::set_mod(p);
            for n in 0..=12 {
                for mode in 0..4 {
                    let mut a = Matrix::<AddMulOperation<DynMIntU32>>::new_with((n, n), |i, j| {
                        let x: u32 = match mode {
                            0 => (p - 1) * u32::from(i == n - 1 - j),
                            1 => p - 1,
                            2 => rng.random(..p) & !1,
                            _ => rng.random(..p),
                        };
                        DynMIntU32::new(x)
                    });
                    let mut dp = vec![DynMIntU32::zero(); 1 << n];
                    dp[0] = DynMIntU32::one();
                    for mask in 1usize..1 << n {
                        let i = n - mask.count_ones() as usize;
                        let mut sum = DynMIntU32::zero();
                        for j in (0..n).rev() {
                            if mask >> j & 1 != 0 {
                                sum = a[i][j] * dp[mask ^ (1 << j)] - sum;
                            }
                        }
                        dp[mask] = sum;
                    }
                    assert_eq!(a.determinant_arbitrary_mod(), dp[(1 << n) - 1]);
                }
            }
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_delayed_reduction() {
        // Overflow of u64 is invisible modulo 2^30, so an odd modulus is checked as well.
        for p in [(1u32 << 30) - 1, 1 << 30] {
            DynMIntU32::set_mod(p);
            let Some(acc) = Delayed::new::<DynModuloU32>() else {
                break;
            };
            let m = u64::from(p);
            for n in 1..=48 {
                let row = vec![p - 1; n];
                let mut sums = vec![(m << 33) - 1; n];
                for _ in 0..2 {
                    acc.add(&mut sums, [(p, &row); 4]);
                }
                acc.reduce(&mut sums);
                assert_eq!(sums, vec![8 * m * (m - 1) - 1; n]);
                let mut output = vec![DynMIntU32::new(p - 1); n];
                acc.combine(&mut output, (0..n).map(|_| (p - 1, row.as_slice())));
                assert_eq!(output, vec![DynMIntU32::from(n - 1); n]);
                let mut divisor = Polynomial(vec![DynMIntU32::new(p - 1); n]);
                divisor.0.push(DynMIntU32::one());
                let [actual, expected] = [Some(acc), None].map(|delayed| {
                    let mut x = Polynomial(vec![DynMIntU32::new(p - 1); n]);
                    x.square_mod(&divisor, delayed, &mut Vec::new());
                    x.0
                });
                assert_eq!(actual, expected);
            }
        }
        DynMIntU32::set_mod(1_000_000_007);
    }

    #[test]
    fn test_binomial_power() {
        for n in [2, 5, 8] {
            let a = Matrix::<AddMulOperation<MInt998244353>>::new_with((n, n), |i, j| {
                if j == (i + 2) % n {
                    MInt::from(3usize)
                } else {
                    MInt::zero()
                }
            });
            for k in [0, 1, n, usize::MAX] {
                let power = MInt::from(3usize).pow(k);
                let expected = Matrix::new_with((n, n), |i, j| {
                    if j == (i + k % n * 2) % n {
                        power
                    } else {
                        MInt::zero()
                    }
                });
                assert_eq!(a.clone().pow_frobenius(k), expected);
            }
        }
    }
}
