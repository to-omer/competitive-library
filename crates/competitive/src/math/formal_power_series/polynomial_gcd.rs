use super::super::advise_huge_pages;
use super::{
    FormalPowerSeries, FormalPowerSeriesCoefficient, MInt, MIntConvert, NttReuse, One, Zero,
};
use std::mem::swap;

impl<T, C> FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: NttReuse<T = Vec<T>>,
    C::F: Clone,
{
    pub fn berlekamp_massey(input: &[T]) -> Self {
        if input.last().is_none_or(|value| value.is_zero())
            && input.iter().all(|value| value.is_zero())
        {
            return Self::one();
        }
        let max_work = if input.len() <= 1536 {
            usize::MAX
        } else {
            input.len().saturating_mul(2)
        };
        if let Some(recurrence) = berlekamp_massey_naive(input, max_work) {
            return Self::from_vec(recurrence);
        }
        let n = input.len();
        let sequence = Self::from_vec(input.to_vec()).trimmed();
        let mut modulus = Self::zeros(n + 1);
        modulus[n] = T::one();
        let [[a00, a01], [_, a11]] =
            Self::half_gcd::<false>(&modulus.data, &sequence.data, n / 2, &mut Self::scaled());
        // The second remainder has degree below n, so the term a10 * x^n vanishes.
        let mut numerator = (&a11 * &sequence).prefix(n).trimmed();
        let mut recurrence = a11;
        if recurrence[0].is_zero() {
            // The determinant is a nonzero constant, so a01[0] is nonzero. Reducing
            // the first row by the second gives order n - deg(numerator) instead
            // of deg(first) + 1.
            let first = (a00 * modulus + &a01 * &sequence).trimmed();
            if first.length() + numerator.length() > n + 1 {
                let (quotient, remainder) = first.div_rem(numerator);
                recurrence = a01 - recurrence * quotient;
                numerator = remainder;
            } else {
                recurrence = a01;
                numerator = first;
            }
        }
        let inverse = T::one() / &recurrence[0];
        for value in recurrence.iter_mut() {
            *value *= &inverse;
        }
        if recurrence.length() <= numerator.length() {
            recurrence.resize(numerator.length() + 1);
        }
        recurrence
    }

    /// Monic gcd over a field, with gcd(0, 0) = 0.
    pub fn gcd(mut self, mut other: Self) -> Self {
        self.trim_tail_zeros();
        other.trim_tail_zeros();
        if self.length() < other.length() {
            swap(&mut self, &mut other);
        }
        if self.length() == 0 {
            return self;
        }
        if other.length() == 1 {
            return Self::one();
        }
        if other.length() != 0 {
            self.reduce_mod(&other);
            swap(&mut self, &mut other);
        }
        let [[u, v], [_, w]] = Self::half_gcd::<false>(
            &self.data,
            &other.data,
            self.length() - 1,
            &mut Self::scaled(),
        );
        if w.length() == self.length() {
            return Self::one();
        }
        let mut g = (u * self + v * other).trimmed();
        g /= g.data.last().unwrap().clone();
        g
    }

    /// Inverse of self modulo a nonzero polynomial over a field.
    /// Returns None if they are not coprime, and zero for a constant modulus.
    pub fn inv_mod(mut self, mut modulus: Self) -> Option<Self> {
        modulus.trim_tail_zeros();
        assert!(modulus.length() > 0);
        if modulus.length() == 1 {
            return Some(Self::zero());
        }
        self.trim_tail_zeros();
        self.reduce_mod(&modulus);
        if self.length() == 0 {
            return None;
        }
        let k = modulus.length() - 1;
        if let Some(n) = Self::gcd_matrix_width(k) {
            let (step, mut matrix) = Self::gcd_matrix::<true, false>(
                &modulus.data,
                &self.data,
                k,
                n,
                &mut Self::scaled(),
            );
            if step.degree != k {
                return None;
            }
            let [[u, v], _] = step.constant;
            let c = u * &modulus[0] + v * &self[0];
            let v = &mut matrix[n..2 * n];
            if k > DIRECT {
                C::transform_interleaved(v, 1, true);
            }
            return Some(Self::from_vec(v[..k].to_vec()).trimmed() / c);
        }
        let [[u, v], [_, w]] =
            Self::half_gcd::<false>(&modulus.data, &self.data, k, &mut Self::scaled());
        if w.length() != modulus.length() {
            return None;
        }
        let constant = u.coeff(0) * &modulus[0] + v.coeff(0) * self.coeff(0);
        Some(v / constant)
    }

    /// Resultant over a field. Zero if either argument is the zero polynomial.
    pub fn resultant(mut self, mut other: Self) -> T {
        self.trim_tail_zeros();
        other.trim_tail_zeros();
        if self.length() == 0 || other.length() == 0 {
            return T::zero();
        }
        let mut result = T::one();
        if self.length() < other.length() {
            if self.length() & 1 == 0 && other.length() & 1 == 0 {
                result = -result;
            }
            swap(&mut self, &mut other);
        }
        if other.length() == 1 {
            return other[0].clone().pow(self.length() - 1);
        }
        let mut degree = self.length() - 1;
        let mut previous = T::one();
        // Each leading coefficient contributes the degree drops on both sides.
        let mut record = |drop: usize, lead: &T| {
            if degree & (degree - drop) & 1 != 0 {
                result = -result.clone();
            }
            result *= (previous.clone() * lead).pow(drop);
            previous = lead.clone();
            degree -= drop;
        };
        record(self.length() - other.length(), other.data.last().unwrap());
        self.reduce_mod(&other);
        swap(&mut self, &mut other);
        Self::half_gcd::<true>(
            &self.data,
            &other.data,
            self.length() - 1,
            &mut Euclid {
                record,
                reduction: Reduction::default(),
            },
        );
        if degree == 0 { result } else { T::zero() }
    }

    /// For pairwise coprime nonconstant factors Q_i over a field and l_i > 0,
    /// returns (S, A) such that self / product Q_i^l_i =
    /// S + sum A[i][j] / Q_i^(j+1), with deg A[i][j] < deg Q_i.
    pub fn partial_fractions(self, mut factors: Vec<(Self, usize)>) -> (Self, Vec<Vec<Self>>) {
        let mut ends = vec![0];
        for (q, count) in &mut factors {
            q.trim_tail_zeros();
            assert!(q.length() > 1 && *count > 0);
            ends.push(ends.last().unwrap() + (q.length() - 1) * *count);
        }
        let n = factors.len();
        if let [(q, count)] = factors.as_slice() {
            let (quotient, residue) = if self.length() <= ends[1] {
                (Self::zero(), self.trimmed())
            } else {
                self.div_rem(q.polynomial_pow(*count))
            };
            let mut parts = Vec::with_capacity(*count);
            residue.split_powers(q, *count, &mut parts);
            return (quotient, vec![parts]);
        }
        if ends[n] == n {
            // For Q_i = a_i (x - r_i) the coefficient is a_i P(r_i) / D'(r_i).
            let points: Vec<_> = factors.iter().map(|(q, _)| -q[0].clone() / &q[1]).collect();
            let denominator =
                Self::product_all(factors.iter().map(|(q, _)| q.iter().cloned()), n + 1);
            let derivatives = denominator.clone().diff().multipoint_evaluation(&points);
            let (quotient, numerator) = self.div_rem(denominator);
            let values = numerator.multipoint_evaluation(&points);
            let parts = factors
                .into_iter()
                .zip(values)
                .zip(derivatives)
                .map(|(((q, _), y), d)| vec![Self::from(y * &q[1] / d).trimmed()])
                .collect();
            return (quotient, parts);
        }
        let mut products = Vec::with_capacity(2 * n - 1);
        Self::denominator_products(&factors, &ends, &mut products);
        let denom = products.pop().unwrap();
        let (quotient, numerator) = if self.length() < denom.0.length() {
            (Self::zero(), self.trimmed())
        } else {
            self.div_rem(denom.0.clone())
        };
        let mut parts = Vec::with_capacity(factors.len());
        Self::split_fraction(
            numerator,
            Self::one(),
            denom,
            &factors,
            &mut products,
            &mut parts,
        );
        (quotient, parts)
    }
}

impl<M, C> FormalPowerSeries<MInt<M>, C>
where
    M: MIntConvert<usize>,
    C: NttReuse<T = Vec<MInt<M>>>,
    C::F: Clone,
{
    /// Recovers a polynomial of degree < n - 2t from n distinct points over
    /// a field. At most t values may be wrong. Returns trimmed coefficients.
    pub fn interpolate_with_errors(points: &[MInt<M>], values: &[MInt<M>], t: usize) -> Self {
        let n = points.len();
        assert!(t <= n / 2);
        let interpolant = Self::interpolate(points, values).trimmed();
        if interpolant.length() <= n - t {
            return interpolant;
        }
        let product = Self::product_all(points.iter().map(|&x| [-x, MInt::one()]), n + 1);
        // The second row cancels the errors: v vanishes at all bad points
        // and u * product + v * interpolant has degree below n - t.
        let [_, [u, v]] =
            Self::half_gcd::<false>(&product.data, &interpolant.data, t, &mut Self::scaled());
        (u * product + &v * interpolant).trimmed() / v
    }
}

// Direct rows need k + 9 slots including the shifted term and SIMD padding.
const DIRECT: usize = 96;

struct Euclid<R> {
    record: R,
    reduction: Reduction,
}

#[derive(Default)]
struct Reduction {
    neg_inverse: u32,
    #[cfg(target_arch = "x86_64")]
    avx2: bool,
}

struct GcdStep<T> {
    degree: usize,
    lead: T,
    constant: [[T; 2]; 2],
}

fn berlekamp_massey_naive<T>(a: &[T], max_work: usize) -> Option<Vec<T>>
where
    T: FormalPowerSeriesCoefficient,
{
    let n = a.len();
    let mut b = Vec::with_capacity(n + 1);
    let mut c = Vec::with_capacity(n + 1);
    let mut temporary = Vec::with_capacity(n + 1);
    b.push(T::one());
    c.push(T::one());
    let mut y = T::one();
    let mut work = 0usize;
    let mut shift = 0;
    for k in 1..=n {
        let c_len = c.len();
        work = work.saturating_add(c_len);
        if work > max_work && c_len > 21 {
            return None;
        }
        // The last coefficient is always one: every correction has positive shift.
        let mut x = a[k - 1].clone();
        for (c, a) in c.iter().zip(&a[k - c_len..k - 1]) {
            x += c.clone() * a.clone();
        }
        // Leave the trailing zeros of the shifted correction implicit.
        shift += 1;
        let b_len = b.len() + shift;
        if x.is_zero() {
            continue;
        }
        let frequency = x.clone() / y.clone();
        let extend = c_len < b_len;
        if extend {
            swap(&mut c, &mut temporary);
            c.clear();
            c.resize_with(b_len - c_len, T::zero);
            c.extend(temporary.iter().cloned());
        }
        let offset = c.len() - b_len;
        for (c, b) in c[offset..].iter_mut().zip(&b) {
            *c -= frequency.clone() * b.clone();
        }
        if extend {
            swap(&mut b, &mut temporary);
            shift = 0;
            y = x;
        }
    }
    c.reverse();
    Some(c)
}

impl<T, C> FormalPowerSeries<T, C>
where
    T: FormalPowerSeriesCoefficient,
    C: NttReuse<T = Vec<T>>,
    C::F: Clone,
{
    fn denominator_products(
        factors: &[(Self, usize)],
        ends: &[usize],
        products: &mut Vec<(Self, usize)>,
    ) {
        if let [(q, count)] = factors {
            products.push((q.polynomial_pow(*count), 1));
            return;
        }
        let middle = (ends[0] + ends[factors.len()]) / 2;
        let split = (ends.partition_point(|&end| end <= middle) - 1).max(1);
        // Store the left subtree last so that splitting can emit terms in input order.
        Self::denominator_products(&factors[split..], &ends[split..], products);
        let right = products.len() - 1;
        Self::denominator_products(&factors[..split], &ends[..=split], products);
        let product = &products[right].0 * &products.last().unwrap().0;
        products.push((product, factors.len()));
    }

    fn split_fraction(
        numerator: Self,
        outside: Self,
        (denom, count): (Self, usize),
        factors: &[(Self, usize)],
        products: &mut Vec<(Self, usize)>,
        parts: &mut Vec<Vec<Self>>,
    ) {
        if count == 1 {
            let (q, power) = &factors[0];
            let inverse = outside.inv_mod(denom.clone()).expect("coprime factors");
            let residue = (numerator * inverse) % denom;
            let mut digits = Vec::with_capacity(*power);
            residue.split_powers(q, *power, &mut digits);
            parts.push(digits);
            return;
        }
        let left = products.pop().unwrap();
        let split = left.1;
        let right = &products[products.len() + 1 - 2 * split].0;
        // At each child the outside factor is the product of all other leaves
        // reduced modulo that child's denominator.
        let a = numerator.clone() % left.0.clone();
        let b = (&outside * right) % left.0.clone();
        let c = numerator % right.clone();
        let d = (outside * &left.0) % right.clone();
        Self::split_fraction(a, b, left, &factors[..split], products, parts);
        let right = products.pop().unwrap();
        Self::split_fraction(c, d, right, &factors[split..], products, parts);
    }

    fn split_powers(self, q: &Self, count: usize, parts: &mut Vec<Self>) {
        if count == 1 {
            parts.push(self);
            return;
        }
        if q.length() == 2 && self.length() <= T::Base::mod_into() {
            // Substitute x = (Q - b) / a. The Taylor shift uses factorials
            // up to the degree of the residue.
            let inverse = T::one() / &q[1];
            let shifted = self.taylor_shift(-q[0].clone() * &inverse);
            let start = parts.len();
            let mut scale = T::one();
            for x in shifted {
                parts.push(Self::from(x * &scale).trimmed());
                scale *= &inverse;
            }
            parts.resize_with(start + count, Self::zero);
            parts[start..].reverse();
            return;
        }
        let low = count / 2;
        let (quotient, remainder) = self.div_rem(q.polynomial_pow(low));
        quotient.split_powers(q, count - low, parts);
        remainder.split_powers(q, low, parts);
    }

    fn reduce_mod(&mut self, modulus: &Self) {
        if self.length() > modulus.length() {
            *self %= modulus.clone();
        } else if self.length() == modulus.length() {
            let factor = self.data.pop().unwrap() / modulus.data.last().unwrap();
            for (x, y) in self.iter_mut().zip(modulus) {
                *x -= factor.clone() * y;
            }
            self.trim_tail_zeros();
        }
    }

    fn scaled() -> Euclid<impl FnMut(usize, &T)> {
        let p = T::Base::mod_into();
        let reduction = if p <= u32::MAX as usize / 3 && T::montgomery_words(&mut []).is_some() {
            Reduction::new(p as u32)
        } else {
            Reduction::default()
        };
        Euclid {
            record: |_, _: &T| {},
            reduction,
        }
    }

    fn gcd_matrix_width(k: usize) -> Option<usize> {
        if k <= DIRECT {
            Some(k + 9)
        } else if k <= C::MAX_CYCLIC_LEN && C::max_interleaved_width() != 0 {
            Some(k.next_power_of_two())
        } else {
            None
        }
    }

    // For deg a > deg b, stop at the first pair (c, d) with
    // deg d < deg a - k <= deg c. The bottom right entry has degree deg a - deg c.
    fn half_gcd<const EXACT: bool>(
        a: &[T],
        b: &[T],
        k: usize,
        state: &mut Euclid<impl FnMut(usize, &T)>,
    ) -> [[Self; 2]; 2] {
        if b.len() < a.len() - k {
            return [[Self::one(), Self::zero()], [Self::zero(), Self::one()]];
        }
        let skip = a.len().saturating_sub(2 * k + 1);
        let (a, b) = (&a[skip..], &b[skip..]);
        if let Some(n) = Self::gcd_matrix_width(k) {
            let (step, mut rows) = Self::gcd_matrix::<false, EXACT>(a, b, k, n, state);
            let mut chunks = rows[..4 * n].chunks_exact_mut(n);
            return std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    let x = chunks.next().unwrap();
                    if k > DIRECT {
                        C::transform_interleaved(x, 1, true);
                    }
                    let mut y = Self::from_vec(x[..(step.degree + 1).min(n)].to_vec());
                    if i == 1 && j == 1 && step.degree == n {
                        y[0] -= &step.lead;
                        y.data.push(step.lead.clone());
                    }
                    y.trimmed()
                })
            });
        }
        let len = k.next_power_of_two();
        let half = len / 2;
        let mut spectra = None;
        let (left, p, q) = if a.len() - b.len() > half {
            (state.record)(a.len() - b.len(), b.last().unwrap());
            let p = Self::from_vec(b.to_vec());
            let (quotient, q) = Self::from_vec(a.to_vec()).div_rem(p.clone());
            (
                [[Self::zero(), Self::one()], [Self::one(), -quotient]],
                p,
                q,
            )
        } else {
            let left = Self::half_gcd::<EXACT>(a, b, half, state);
            let n = a.len() + 1 - left[1][1].length();
            let [p, q] = if len <= C::MAX_CYCLIC_LEN {
                let l = left
                    .each_ref()
                    .map(|row| row.each_ref().map(|x| C::transform(x.data.clone(), len)));
                let apply = |a: &[T], b: &[T], n| {
                    let f = Self::cyclic(a, len);
                    let g = Self::cyclic(b, len);
                    l.each_ref().map(|[x, y]| Self::dot(x, &f, y, &g, n))
                };
                let mut pair = apply(a, b, n.min(len));
                if n > len {
                    // The low e coefficients separate the two overlapping ends
                    // of the cyclic product. Only the second row can wrap at e.
                    let e = n - len;
                    let mut low = apply(&a[..e], &b[..e], e);
                    if a.len() == 2 * len + 1 {
                        low[1][0] -= left[1][1].data.last().unwrap().clone() * &b[e - 1];
                    }
                    for (z, prefix) in pair.iter_mut().zip(low) {
                        z.data.extend_from_within(..e);
                        let (head, tail) = z.data.split_at_mut(len);
                        for ((x, y), v) in head.iter_mut().zip(tail).zip(prefix) {
                            *y -= &v;
                            *x = v;
                        }
                    }
                }
                spectra = Some(l);
                pair.map(Self::trimmed)
            } else {
                let f = Self::from_vec(a.to_vec());
                let g = Self::from_vec(b.to_vec());
                left.each_ref().map(|[u, v]| (u * &f + v * &g).trimmed())
            };
            (left, p, q)
        };
        if q.length() < a.len() - k {
            return left;
        }
        let right = Self::half_gcd::<EXACT>(&p.data, &q.data, k + p.length() - a.len(), state);
        if len > C::MAX_CYCLIC_LEN {
            return right.map(|[u, v]| {
                std::array::from_fn(|j| (&u * &left[0][j] + &v * &left[1][j]).trimmed())
            });
        }
        // Only the highest coefficient of the bottom right entry can wrap.
        let n = left[1][1].length() + right[1][1].length() - 1;
        let top = (n > len)
            .then(|| left[1][1].data.last().unwrap().clone() * right[1][1].data.last().unwrap());
        let l = spectra.unwrap_or_else(|| left.map(|row| row.map(|x| C::transform(x.data, len))));
        let mut product = right.map(|[u, v]| {
            let x = C::transform(u.data, len);
            let y = C::transform(v.data, len);
            std::array::from_fn(|j| Self::dot(&x, &l[0][j], &y, &l[1][j], n.min(len)).trimmed())
        });
        if let Some(top) = top {
            let w = &mut product[1][1];
            w.resize(n);
            w[0] -= &top;
            w[n - 1] = top;
        }
        product
    }

    fn cyclic(a: &[T], size: usize) -> C::F {
        let mut x = Vec::with_capacity(size);
        x.extend_from_slice(&a[..size.min(a.len())]);
        for chunk in a[x.len()..].chunks(size) {
            for (v, w) in x.iter_mut().zip(chunk) {
                *v += w;
            }
        }
        C::transform(x, size)
    }

    fn dot(a: &C::F, b: &C::F, c: &C::F, d: &C::F, n: usize) -> Self {
        if let Some(sum) = C::try_dot_product([a, c], [b, d]) {
            return Self::from_vec(C::inverse_transform(sum, n));
        }
        let mut x = a.clone();
        let mut y = c.clone();
        C::multiply(&mut x, b);
        C::multiply(&mut y, d);
        Self::from_vec(C::inverse_transform(x, n)) + Self::from_vec(C::inverse_transform(y, n))
    }

    fn euclid<const EXACT: bool>(
        a: &[T],
        b: &[T],
        k: usize,
        state: &mut Euclid<impl FnMut(usize, &T)>,
        out: &mut [T],
        buf: &mut [T],
    ) -> GcdStep<T> {
        #[cfg(target_arch = "x86_64")]
        if !EXACT && state.reduction.avx2 {
            // SAFETY: selected once by Reduction::new for this computation.
            return unsafe { Self::euclid_avx2(a, b, k, state, out, buf) };
        }
        Self::euclid_inner::<EXACT, false>(a, b, k, state, out, buf)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn euclid_avx2(
        a: &[T],
        b: &[T],
        k: usize,
        state: &mut Euclid<impl FnMut(usize, &T)>,
        out: &mut [T],
        buf: &mut [T],
    ) -> GcdStep<T> {
        Self::euclid_inner::<false, true>(a, b, k, state, out, buf)
    }

    #[inline(always)]
    fn euclid_inner<const EXACT: bool, const AVX2: bool>(
        a: &[T],
        b: &[T],
        k: usize,
        state: &mut Euclid<impl FnMut(usize, &T)>,
        out: &mut [T],
        buf: &mut [T],
    ) -> GcdStep<T> {
        let target = a.len() - k - 1;
        let size = out.len() / 4;
        let width = a.len() + 8;
        let mut more;
        let scratch = if buf.len() < width * 2 {
            more = vec![T::zero(); width * 2];
            &mut more[..]
        } else {
            buf
        };
        let (mut p, mut q) = scratch[..width * 2].split_at_mut(width);
        p.fill(T::zero());
        q.fill(T::zero());
        p[1..=a.len()].clone_from_slice(a);
        q[1..=b.len()].clone_from_slice(b);
        let mut n = a.len() - 1;
        let mut m = b.len() - 1;
        // Each row starts with a zero for the shifted term, followed by
        // whole eight-coefficient blocks. The padding stays zero as the row grows.
        let cap = k + 9;
        out.fill(T::zero());
        let mut slots = out.chunks_exact_mut(size);
        let mut rows: [[&mut [T]; 2]; 2] =
            std::array::from_fn(|_| std::array::from_fn(|_| slots.next().unwrap()));
        let mut flip = false;
        rows[0][0][1] = T::one();
        rows[1][1][1] = T::one();
        loop {
            let drop = n - m;
            (state.record)(drop, &q[m + 1]);
            rows.swap(0, 1);
            flip = !flip;
            let [u, v] = &mut rows;
            // Lower coefficients can no longer affect subsequent quotients.
            let lo = target.saturating_sub(m - target);
            let w = a.len() - m;
            if !EXACT {
                // Eliminate two leading terms at a time. Scaling both the
                // remainder and its row avoids inverting the divisor's lead.
                let mut high = drop;
                loop {
                    let offset = high.saturating_sub(1);
                    let (scale, linear, constant) = if high == 0 {
                        (q[m + 1].clone(), T::zero(), -p[m + 1].clone())
                    } else {
                        let lead = &p[m + high + 1];
                        let scale = q[m + 1].clone() * &q[m + 1];
                        let linear = -lead.clone() * &q[m + 1];
                        let constant = lead.clone() * &q[m] - p[m + high].clone() * &q[m + 1];
                        (scale, linear, constant)
                    };
                    let update = |a: &mut [T], b: &mut [T], len: usize| {
                        let p = T::Base::mod_into();
                        if p <= u32::MAX as usize / 3 {
                            let mut weights = [scale.clone(), linear.clone(), constant.clone()];
                            if let Some(words) = T::montgomery_words(&mut weights) {
                                let n = len.next_multiple_of(8);
                                state.reduction.combine_linear::<AVX2>(
                                    T::montgomery_words(&mut a[1..=n]).unwrap(),
                                    T::montgomery_words(&mut b[..=n]).unwrap(),
                                    words,
                                    p as u32,
                                );
                            } else {
                                let [u, v, w] = weights.map(|x| x.into() as u64);
                                for (x, y) in a[1..=len].iter_mut().zip(b.windows(2)) {
                                    let sum = x.clone().into() as u64 * u
                                        + y[0].clone().into() as u64 * v
                                        + y[1].clone().into() as u64 * w;
                                    *x = T::from((sum % p as u64) as usize);
                                }
                            }
                            return;
                        }
                        for (x, y) in a[1..=len].iter_mut().zip(b.windows(2)) {
                            *x = x.clone() * &scale
                                + y[0].clone() * &linear
                                + y[1].clone() * &constant;
                        }
                    };
                    let start = lo.max(offset);
                    for z in &mut p[lo + 1..=start] {
                        *z *= &scale;
                    }
                    update(
                        &mut p[start..],
                        &mut q[start - offset..],
                        m + offset - start,
                    );
                    for (x, y) in u.iter_mut().zip(&mut *v) {
                        for z in &mut y[1..=offset] {
                            *z *= &scale;
                        }
                        update(&mut y[offset..], x, w - offset);
                    }
                    if offset == 0 {
                        break;
                    }
                    high = offset - 1;
                }
            } else {
                let inverse = -T::one() / &q[m + 1];
                for j in (0..=drop).rev() {
                    let t = p[m + j + 1].clone() * &inverse;
                    for (x, y) in p[j + 1..j + 1 + m].iter_mut().zip(&q[1..]) {
                        *x += t.clone() * y;
                    }
                    for (x, y) in u.iter().zip(&mut *v) {
                        for (s, t0) in y[j + 1..=w].iter_mut().zip(&x[1..]) {
                            *s += t.clone() * t0;
                        }
                    }
                }
            }
            let Some(d) = p[target + 1..=m].iter().rposition(|x| !x.is_zero()) else {
                break;
            };
            n = m;
            m = d + target;
            swap(&mut p, &mut q);
        }
        let d = a.len() - 1 - m;
        let lead = rows[1][1][d + 1].clone();
        let vals = rows
            .each_ref()
            .map(|row| row.each_ref().map(|x| x[1].clone()));
        if flip {
            let (a, b) = out.split_at_mut(2 * size);
            a.swap_with_slice(b);
        }
        for z in out.chunks_exact_mut(size) {
            z[..cap].rotate_left(1);
        }
        GcdStep {
            degree: d,
            lead,
            constant: vals,
        }
    }

    // The first four slots hold coefficients for direct division, otherwise
    // transforms. The remaining slots are shared scratch space.
    fn gcd_matrix<const INVERSE: bool, const EXACT: bool>(
        a: &[T],
        b: &[T],
        k: usize,
        n: usize,
        state: &mut Euclid<impl FnMut(usize, &T)>,
    ) -> (GcdStep<T>, Vec<T>) {
        if k <= DIRECT {
            let mut work = vec![T::zero(); 4 * n + 2 * (a.len() + 8)];
            let (out, buf) = work.split_at_mut(4 * n);
            let step = Self::euclid::<EXACT>(a, b, k, state, out, buf);
            return (step, work);
        }
        // Four entries for the output and two matrices for each recursion
        // level. The output also holds the pair of remainders during recursion.
        let mut work = Vec::with_capacity(20 * n);
        advise_huge_pages(&mut work);
        work.resize(20 * n, T::zero());
        let (out, buf) = work.split_at_mut(4 * n);
        let step = Self::advance::<INVERSE, EXACT, INVERSE>(a, b, k, state, out, buf);
        (step, work)
    }

    // Reuse the cyclic transform and compute just the negacyclic half.
    // When the leading term wraps, the sign change costs twice that term.
    fn extend_matrix(
        spectra: &mut [T],
        from: usize,
        to: usize,
        step: &GcdStep<T>,
        second_column_only: bool,
    ) {
        if from == to {
            return;
        }
        for (j, row) in spectra.chunks_exact_mut(to).enumerate() {
            if second_column_only && j % 2 == 0 {
                continue;
            }
            let (low, upper) = row.split_at_mut(from);
            if from * 2 == to {
                upper.clone_from_slice(low);
                C::transform_interleaved(upper, 1, true);
                if j == 3 && step.degree == from {
                    upper[0] -= &step.lead;
                    upper[0] -= &step.lead;
                }
                C::transform_interleaved_negacyclic(upper, 1, false);
            } else {
                C::transform_interleaved(low, 1, true);
                upper.fill(T::zero());
                if j == 3 && step.degree == from {
                    low[0] -= &step.lead;
                    upper[0] = step.lead.clone();
                }
                C::transform_interleaved(row, 1, false);
            }
        }
    }

    fn store_matrix(m: [[Self; 2]; 2], out: &mut [T]) -> GcdStep<T> {
        let d = m[1][1].length() - 1;
        let lead = m[1][1][d].clone();
        let a = m.each_ref().map(|row| row.each_ref().map(|x| x.coeff(0)));
        let n = out.len() / 4;
        for (z, x) in out.chunks_exact_mut(n).zip(m.into_iter().flatten()) {
            let l = n.min(x.length());
            z[..l].clone_from_slice(&x.data[..l]);
            z[l..n].fill(T::zero());
            if x.length() > n {
                z[0] += &x[n];
            }
            C::transform_interleaved(z, 1, false);
        }
        GcdStep {
            degree: d,
            lead,
            constant: a,
        }
    }

    // Each of the four slots contains a transform in its prefix. For
    // inversion only the top right entry and the constant matrix survive;
    // thus the right recursion needs only the first row.
    fn advance<const INVERSE: bool, const EXACT: bool, const FIRST_ROW: bool>(
        a: &[T],
        b: &[T],
        k: usize,
        state: &mut Euclid<impl FnMut(usize, &T)>,
        out: &mut [T],
        buf: &mut [T],
    ) -> GcdStep<T> {
        let skip = a.len().saturating_sub(2 * k + 1);
        let (a, b) = (&a[skip..], &b[skip..]);
        let size = out.len() / 4;
        if k <= DIRECT {
            let step = Self::euclid::<EXACT>(a, b, k, state, out, buf);
            for z in out.chunks_exact_mut(size) {
                C::transform_interleaved(z, 1, false);
            }
            return step;
        }
        let n = k.next_power_of_two();
        let half = n / 2;
        // A large quotient may leave the right child at the same transform length.
        let mut more;
        let buf = if buf.len() < 8 * n {
            more = vec![T::zero(); 16 * n];
            &mut more[..]
        } else {
            buf
        };
        let (l, buf) = buf.split_at_mut(4 * n);
        let (dst, src) = out.split_at_mut(2 * n);
        let src = &mut src[..2 * n];
        let left;
        let remainder;
        let (x, y) = if a.len() - b.len() > half {
            let p = Self::from_vec(b.to_vec());
            (state.record)(a.len() - b.len(), b.last().unwrap());
            let (q, r) = Self::from_vec(a.to_vec()).div_rem(p);
            left = Self::store_matrix([[Self::zero(), Self::one()], [Self::one(), -q]], l);
            remainder = r;
            (b, &remainder.data[..])
        } else {
            left = Self::advance::<false, EXACT, false>(a, b, half, state, l, buf);
            let m = a.len() - left.degree;
            let from = if half <= DIRECT { n } else { half };
            let len = if m <= half { from } else { n };
            Self::extend_matrix(l, from, len, &left, false);
            let mat = std::array::from_fn(|j| {
                [
                    &l[2 * j * n..2 * j * n + len],
                    &l[(2 * j + 1) * n..(2 * j + 1) * n + len],
                ]
            });
            let (tmp, work) = buf.split_at_mut(2 * len);
            let mut apply = |a: &[T], b: &[T], u: &mut [T], v: &mut [T]| {
                let (f, g) = tmp.split_at_mut(len);
                for (x, y) in [(&mut *f, a), (&mut *g, b)] {
                    let z = y.len().min(len);
                    x[..z].clone_from_slice(&y[..z]);
                    x[z..].fill(T::zero());
                    for chunk in y[z..].chunks(len) {
                        for (r, s) in x.iter_mut().zip(chunk) {
                            *r += s;
                        }
                    }
                    C::transform_interleaved(x, 1, false);
                }
                C::multiply_pairs([f, g], mat, [&mut u[..len], &mut v[..len]]);
                C::transform_interleaved(&mut u[..len], 1, true);
                C::transform_interleaved(&mut v[..len], 1, true);
            };
            apply(a, b, dst, src);
            // Only the first m - len coefficients wrap. Compute these
            // coefficients separately; at degree len the lower right entry
            // times the prefix of b can itself wrap onto coefficient zero.
            if m > len {
                let e = m - len;
                let (c, d) = work.split_at_mut(len);
                apply(&a[..e], &b[..e], c, d);
                if a.len() == 2 * len + 1 {
                    d[0] -= left.lead.clone() * &b[e - 1];
                }
                for (z, f) in [(&mut *dst, c), (&mut *src, d)] {
                    let (lo, hi) = z.split_at_mut(len);
                    for ((v, w), x) in lo.iter_mut().zip(hi).zip(&f[..e]) {
                        *w = v.clone() - x;
                        *v = x.clone();
                    }
                }
            }
            Self::extend_matrix(l, len, n, &left, INVERSE);
            let last = src[..m - 1]
                .iter()
                .rposition(|x| !x.is_zero())
                .map_or(0, |i| i + 1);
            (&dst[..m], &src[..last])
        };
        if y.len() < a.len() - k {
            for (z, x) in out.chunks_exact_mut(size).zip(l.chunks_exact(n)) {
                z[..n].clone_from_slice(x);
            }
            return left;
        }
        let (r, buf) = buf.split_at_mut(4 * n);
        let remaining = k - left.degree;
        let right = Self::advance::<false, EXACT, FIRST_ROW>(x, y, remaining, state, r, buf);
        let from = if remaining <= DIRECT {
            n
        } else {
            remaining.next_power_of_two()
        };
        Self::extend_matrix(
            &mut r[..if FIRST_ROW { 2 * n } else { 4 * n }],
            from,
            n,
            &right,
            false,
        );
        let d = left.degree + right.degree;
        let lead = left.lead * right.lead;
        let cons = right.constant.map(|[x, y]| {
            std::array::from_fn(|i| {
                x.clone() * &left.constant[0][i] + y.clone() * &left.constant[1][i]
            })
        });
        let m = [[&l[..n], &l[2 * n..3 * n]], [&l[n..2 * n], &l[3 * n..]]];
        for (i, row) in r.chunks_exact(2 * n).enumerate() {
            let pair = [&row[..n], &row[n..]];
            let (v, w) = out[2 * i * size..].split_at_mut(size);
            if INVERSE {
                if d == k {
                    C::multiply_pairs(pair, [m[1]], [&mut w[..n]]);
                }
                break;
            }
            C::multiply_pairs(pair, m, [&mut v[..n], &mut w[..n]]);
            if FIRST_ROW {
                break;
            }
        }
        GcdStep {
            degree: d,
            lead,
            constant: cons,
        }
    }
}

impl Reduction {
    fn new(p: u32) -> Self {
        // p is its own inverse modulo 8. Each step doubles the precision.
        let mut inv = p;
        for _ in 0..4 {
            inv = inv.wrapping_mul(2u32.wrapping_sub(p.wrapping_mul(inv)));
        }
        Self {
            neg_inverse: inv.wrapping_neg(),
            #[cfg(target_arch = "x86_64")]
            avx2: is_x86_feature_detected!("avx2"),
        }
    }

    // For p <= (2^32 - 1) / 3, the three products sum to less than
    // p * 2^32, so a single Montgomery reduction suffices.
    #[inline(always)]
    fn combine_linear<const AVX2: bool>(&self, a: &mut [u32], b: &[u32], weights: &[u32], p: u32) {
        let r = self.neg_inverse;
        let weights: [u32; 3] = weights.try_into().unwrap();
        #[cfg(target_arch = "x86_64")]
        if AVX2 {
            // SAFETY: instantiated with AVX2 only by euclid_avx2.
            return unsafe { combine_linear_avx2(a, b, weights, p, r) };
        }
        let [x, y, z] = weights.map(u64::from);
        for (u, v) in a.iter_mut().zip(b.windows(2)) {
            let sum = x * u64::from(*u) + y * u64::from(v[0]) + z * u64::from(v[1]);
            let t = ((sum + u64::from((sum as u32).wrapping_mul(r)) * u64::from(p)) >> 32) as u32;
            *u = t.min(t.wrapping_sub(p));
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn combine_linear_avx2(a: &mut [u32], b: &[u32], weights: [u32; 3], p: u32, r: u32) {
    use std::arch::x86_64::*;
    let [x, y, z] = weights.map(|w| _mm256_set1_epi32(w as i32));
    let p = _mm256_set1_epi32(p as i32);
    let r = _mm256_set1_epi32(r as i32);
    let sum = |a, b, c| {
        _mm256_add_epi64(
            _mm256_mul_epu32(a, x),
            _mm256_add_epi64(_mm256_mul_epu32(b, y), _mm256_mul_epu32(c, z)),
        )
    };
    let reduce = |t| _mm256_add_epi64(t, _mm256_mul_epu32(_mm256_mul_epu32(t, r), p));
    for (u, (v, w)) in a
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip(b.as_chunks::<8>().0.iter().zip(b[1..].as_chunks::<8>().0))
    {
        // SAFETY: each reference covers eight words.
        unsafe {
            let a = _mm256_loadu_si256(u.as_ptr().cast());
            let b = _mm256_loadu_si256(v.as_ptr().cast());
            let c = _mm256_loadu_si256(w.as_ptr().cast());
            let even = reduce(sum(a, b, c));
            let odd = reduce(sum(
                _mm256_srli_epi64::<32>(a),
                c,
                _mm256_srli_epi64::<32>(c),
            ));
            let t = _mm256_or_si256(_mm256_srli_epi64::<32>(even), odd);
            _mm256_storeu_si256(
                u.as_mut_ptr().cast(),
                _mm256_min_epu32(t, _mm256_sub_epi32(t, p)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DIRECT, Reduction, berlekamp_massey_naive};
    use crate::{
        math::{
            Convolve, Convolve998244353, FormalPowerSeries, FormalPowerSeriesCoefficient, Fps,
            Fps998244353, MIntConvolve, NttReuse,
            number_theoretic_transform::Montgomery32NttModulus,
        },
        num::{
            MInt, MIntConvert, One, Zero,
            mint_basic::Modulo1000000009,
            montgomery::{
                MInt998244353, Modulo167772161, Modulo469762049, Modulo998244353,
                MontgomeryReduction32,
            },
        },
        tools::{Xorshift, testutil::sample_usize},
    };

    struct Modulo<const P: u32>;
    impl<const P: u32> MontgomeryReduction32 for Modulo<P> {
        const MOD: u32 = P;
    }
    impl<const P: u32> Montgomery32NttModulus for Modulo<P> {}

    fn polynomial<P, C>(rng: &mut Xorshift, n: usize) -> FormalPowerSeries<MInt<P>, C>
    where
        P: MIntConvert<usize>,
    {
        rng.random_iter(0..P::mod_into())
            .take(n)
            .map(MInt::from)
            .collect()
    }

    fn verify<T, C>(sequence: &[T], _: &FormalPowerSeries<T, C>)
    where
        T: Copy + FormalPowerSeriesCoefficient + std::fmt::Debug,
        C: NttReuse<T = Vec<T>>,
        C::F: Clone,
    {
        let expected = berlekamp_massey_naive(sequence, usize::MAX).unwrap();
        let actual: FormalPowerSeries<T, C> = FormalPowerSeries::berlekamp_massey(sequence);
        assert_eq!(actual.length(), expected.len());
        assert_eq!(actual[0], T::one());
        for i in actual.length() - 1..sequence.len() {
            let value = actual
                .iter()
                .enumerate()
                .fold(T::zero(), |sum, (j, &coefficient)| {
                    sum + coefficient * sequence[i - j]
                });
            assert!(value.is_zero());
        }
    }

    #[test]
    fn test_berlekamp_massey() {
        let mut rng = Xorshift::default();
        let direct_marker: Fps998244353 = FormalPowerSeries::zero();
        let arbitrary_marker: Fps<Modulo1000000009> = FormalPowerSeries::zero();
        for iteration in 0..20 {
            let n = if iteration < 2 {
                iteration
            } else if iteration < 5 {
                rng.random(0..=256)
            } else if iteration == 15 {
                1537
            } else {
                rng.random(257..=600)
            };
            let mut direct: Vec<MInt998244353> = rng.random_iter(..).take(n).collect();
            if iteration >= 5 && iteration % 5 == 0 {
                let degree = rng.random(n * 5 / 8..n * 7 / 8);
                let ratio: MInt998244353 = rng.random(2u32..998244351).into();
                let mut recurrence: Vec<MInt998244353> =
                    rng.random_iter(..).take(degree + 1).collect();
                if recurrence[degree].is_zero() {
                    recurrence[degree] = MInt998244353::one();
                }
                direct[0] = MInt998244353::one();
                for i in 1..degree {
                    direct[i] = direct[i - 1] * ratio;
                }
                for i in degree..n {
                    direct[i] = (1..=degree).fold(MInt998244353::zero(), |sum, j| {
                        sum + recurrence[j] * direct[i - j]
                    });
                }
            } else if iteration % 3 == 0 {
                direct
                    .iter_mut()
                    .skip(n * 3 / 4)
                    .for_each(|x| *x = Zero::zero());
            }
            verify(&direct, &direct_marker);

            let mut arbitrary: Vec<MInt<Modulo1000000009>> = rng.random_iter(..).take(n).collect();
            if iteration % 4 == 0 {
                arbitrary
                    .iter_mut()
                    .take(if iteration == 4 { n } else { n / 4 })
                    .for_each(|x| *x = Zero::zero());
            } else if iteration == 15 {
                arbitrary[n - 1] = Zero::zero();
            }
            verify(&arbitrary, &arbitrary_marker);
        }
        for n in [1537, rng.random(769usize..=1024) * 2] {
            for (degree, start) in [
                (n / 4, n / 4),
                (n / 2, n / 2),
                (n * 3 / 4, n * 3 / 4),
                (n / 2 - 1, n / 2 - 9),
                (n / 2 - 1, n / 2),
            ] {
                let mut sequence: Vec<MInt998244353> = rng.random_iter(..).take(start).collect();
                for i in start..n {
                    let mut value = sequence[i - 1];
                    if i >= degree {
                        value += sequence[i - degree];
                    }
                    sequence.push(value);
                }
                verify(&sequence, &direct_marker);
                // Breaking the last relation makes the middle convergent divisible by x.
                sequence[n - 1] += MInt998244353::one();
                verify(&sequence, &direct_marker);
            }
        }
    }

    #[test]
    fn test_combine_linear() {
        let mut rng = Xorshift::default();
        // For 1431642533 the maximum words reduce to almost 2p, above i32::MAX.
        for p in [3, 193, 998244353, u32::MAX / 3, 1431642533] {
            for n in (0..=24).step_by(8) {
                for max in [true, false] {
                    let mut words = |n| -> Vec<u32> {
                        (0..n)
                            .map(|_| if max { p - 1 } else { rng.random(0..p) })
                            .collect()
                    };
                    let (mut a, b, w) = (words(n), words(n + 1), words(3));
                    let expected: Vec<u64> = (0..n)
                        .map(|i| {
                            let [x, y, z] = [(w[0], a[i]), (w[1], b[i]), (w[2], b[i + 1])]
                                .map(|(x, y)| u128::from(x) * u128::from(y));
                            ((x + y + z) % u128::from(p)) as u64
                        })
                        .collect();
                    let reduction = Reduction::new(p);
                    #[cfg(target_arch = "x86_64")]
                    let mut v = a.clone();
                    reduction.combine_linear::<false>(&mut a, &b, &w, p);
                    #[cfg(target_arch = "x86_64")]
                    if reduction.avx2 {
                        reduction.combine_linear::<true>(&mut v, &b, &w, p);
                        assert_eq!(a, v);
                    }
                    for (x, y) in a.into_iter().zip(expected) {
                        assert!(x < p);
                        assert_eq!((u64::from(x) << 32) % u64::from(p), y);
                    }
                }
            }
        }
    }

    #[test]
    fn test_gcd_and_inverse() {
        fn check<P, C>()
        where
            P: MIntConvert<usize>,
            C: NttReuse<T = Vec<MInt<P>>>,
            C::F: Clone,
        {
            let mut rng = Xorshift::default();
            let mut lengths = sample_usize(&mut rng, 8, 0..=258, 8);
            lengths.extend(DIRECT..=DIRECT + 2);
            // At 226 the right child of the inverse has degree bound DIRECT.
            lengths.extend([226, 300]);
            lengths.sort_unstable();
            lengths.dedup();
            for n in lengths {
                let mut sizes = vec![0, n / 2, n.saturating_sub(1), n, n + 1];
                if n == DIRECT.next_power_of_two() {
                    // The first quotient has degree half the transform length or one more.
                    sizes.extend([2 * n, 2 * n + 1]);
                }
                for m in sizes {
                    let generate = |rng: &mut Xorshift, d: usize| {
                        let mut f: FormalPowerSeries<MInt<P>, ()> = polynomial(rng, d);
                        if let Some(lead) = f.data.last_mut() {
                            *lead = -MInt::one();
                        }
                        f
                    };
                    let (f, g) = if n > 1 && m >= n {
                        // Build the Euclidean chain backwards, starting with its gcd.
                        let mut f = generate(&mut rng, if m == n { n / 2 + 1 } else { 1 });
                        if m == n {
                            f[0] = MInt::zero();
                        }
                        let mut g = FormalPowerSeries::zero();
                        // At 300 the wide quotient starts a right child with used scratch space.
                        let (low, wide) = if n == 300 { (40, 80) } else { (n * 2 / 5, n) };
                        while f.length() < n {
                            let left = n - f.length();
                            let d = if m > n && (low..low + 3).contains(&f.length()) {
                                left.min(wide)
                            } else {
                                rng.random(1..=left.min(3))
                            };
                            let q = generate(&mut rng, d + 1);
                            (f, g) = (&f * q + g, f);
                        }
                        let q = generate(&mut rng, m - n + 1);
                        let g = &f * q + g;
                        (f, g)
                    } else {
                        (generate(&mut rng, n), generate(&mut rng, m))
                    };
                    let mut a = FormalPowerSeries::<_, C>::from_vec(f.data.clone());
                    let mut b = FormalPowerSeries::<_, C>::from_vec(g.data.clone());
                    if m != n {
                        a.resize(n + 2);
                        b.resize(m + 1);
                    }
                    let mut x = f.clone();
                    let mut y = g.clone();
                    while y.length() != 0 {
                        let r = (x % y.clone()).trimmed();
                        x = y;
                        y = r;
                    }
                    if let Some(&lead) = x.data.last() {
                        x *= lead.inv();
                    }
                    assert_eq!(a.clone().gcd(b.clone()).data, x.data, "{n} {m}");
                    if m != 0 {
                        let inv = a.inv_mod(b);
                        assert_eq!(inv.is_some(), x.length() == 1);
                        if let Some(h) = inv {
                            assert!(h.length() < m);
                            assert_eq!(h, h.clone().trimmed());
                            let product = f * FormalPowerSeries::from_vec(h.data);
                            assert!(((product - MInt::one()) % g).trimmed().is_zero(), "{n} {m}");
                        }
                    }
                }
            }
        }
        check::<Modulo998244353, Convolve998244353>();
        // At transform length 512 the CRT capacity allows just one product.
        check::<
            Modulo1000000009,
            Convolve<(
                Modulo1000000009,
                (Modulo<12289>, Modulo167772161, Modulo469762049),
            )>,
        >();
        // The cyclic length limit is above DIRECT but below the longest input.
        check::<Modulo<257>, Convolve<Modulo<257>>>();
        check::<Modulo<2013265921>, Convolve<Modulo<2013265921>>>();
    }

    #[test]
    fn test_resultant() {
        fn check<P, C>()
        where
            P: MIntConvert<usize>,
            C: NttReuse<T = Vec<MInt<P>>>,
            C::F: Clone,
        {
            let mut rng = Xorshift::default();
            for n in sample_usize(&mut rng, 8, 0..=257, 12) {
                let roots = polynomial::<P, C>(&mut rng, n).data;
                let mut f = FormalPowerSeries::<_, C>::from(-MInt::one());
                for &x in &roots {
                    f = (&f << 1) - f * x;
                }
                assert!(f.clone().resultant(FormalPowerSeries::zero()).is_zero());
                assert!(FormalPowerSeries::zero().resultant(f.clone()).is_zero());
                for m in [0, n / 3, n.saturating_sub(1), n, n + 1] {
                    f.resize(n + 1);
                    let mut g: FormalPowerSeries<MInt<P>, C> = polynomial(&mut rng, m + 1);
                    g[m] = MInt::from(3);
                    if m >= n {
                        // The remainder modulo f drops several degrees at once.
                        g = &f * (g >> n) + polynomial(&mut rng, n / 3);
                    }
                    let mut expected = (-MInt::<P>::one()).pow(m);
                    for &x in &roots {
                        expected *= g.eval(x);
                    }
                    g.resize(m + 2);
                    f.resize(n + 3);
                    assert_eq!(f.clone().resultant(g.clone()), expected);
                    if n & m & 1 != 0 {
                        expected = -expected;
                    }
                    assert_eq!(g.resultant(f.clone()), expected);
                }
                if n != 0 {
                    assert!(f.clone().resultant(f).is_zero());
                }
            }
        }
        check::<Modulo998244353, Convolve998244353>();
        check::<Modulo<193>, Convolve<Modulo<193>>>();
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>();
    }

    #[test]
    fn test_partial_fractions() {
        fn check<P, C>()
        where
            P: MIntConvert<usize>,
            C: NttReuse<T = Vec<MInt<P>>>,
            C::F: Clone,
        {
            let mut rng = Xorshift::default();
            for (n, linear) in sample_usize(&mut rng, 8, 0..=32, 12)
                .into_iter()
                .map(|n| (n, false))
                .chain(
                    sample_usize(&mut rng, 4, 1..=129, 4)
                        .into_iter()
                        .map(|n| (n, true)),
                )
            {
                let mut factors = Vec::new();
                let mut expected = Vec::new();
                let quotient = polynomial(&mut rng, (n + 1) % 4).trimmed();
                let mut numerator = quotient.clone();
                let mut denominator = FormalPowerSeries::<MInt<P>, C>::one();
                let mut root = MInt::<P>::zero();
                for _ in 0..n {
                    let mut q =
                        FormalPowerSeries::<MInt<P>, C>::from(-MInt::<P>::from(factors.len() + 1));
                    let degree = if linear || n == 2 {
                        1
                    } else {
                        rng.random(1..=4)
                    };
                    for _ in 0..degree {
                        q = (&q << 1) - q * root;
                        root += MInt::<P>::one();
                    }
                    let count = if linear {
                        1
                    } else if n == 1 {
                        129
                    } else {
                        rng.random(1..=5)
                    };
                    let mut terms = Vec::new();
                    let mut local = FormalPowerSeries::<MInt<P>, C>::zero();
                    for _ in 0..count {
                        let len = rng.random(0..=degree);
                        let term = polynomial(&mut rng, len).trimmed();
                        local = local * &q + &term;
                        numerator *= &q;
                        terms.push(term);
                    }
                    numerator += local * &denominator;
                    for _ in 0..count {
                        denominator *= &q;
                    }
                    q.resize(degree + 3);
                    factors.push((q, count));
                    expected.push(terms);
                }
                let expected = (quotient, expected);
                numerator.resize(numerator.length() + (n + 2) % 3);
                assert_eq!(numerator.partial_fractions(factors), expected);
            }
        }
        check::<Modulo998244353, Convolve998244353>();
        check::<Modulo<193>, Convolve<Modulo<193>>>();

        let mut rng = Xorshift::default();
        type Small = FormalPowerSeries<MInt<Modulo<193>>, Convolve<Modulo<193>>>;
        let q = Small::from_vec(vec![MInt::one(), MInt::from(3)]);
        assert_eq!(
            Small::zeros(1).partial_fractions(vec![(q.clone(), 1)]),
            (Small::zero(), vec![vec![Small::zero()]])
        );
        for count in [193, 194] {
            let mut f = Small::one();
            let mut expected = vec![Small::one()];
            for _ in 1..count {
                let x = MInt::from(rng.random(0..193usize));
                f = f * &q + x;
                expected.push(Small::from(x).trimmed());
            }
            assert_eq!(
                f.partial_fractions(vec![(q.clone(), count)]),
                (Small::zero(), vec![expected])
            );
        }
    }

    #[test]
    fn test_interpolate_with_errors() {
        fn check<P, C>(lengths: impl IntoIterator<Item = usize>)
        where
            P: MIntConvert<usize>,
            C: NttReuse<T = Vec<MInt<P>>>,
            C::F: Clone,
        {
            let mut rng = Xorshift::default();
            for n in lengths {
                let mut points: Vec<MInt<P>> = (0..n).map(MInt::from).collect();
                rng.shuffle(&mut points);
                for t in [0, n / 3, n / 2] {
                    let mut f: FormalPowerSeries<MInt<P>, C> = polynomial(&mut rng, n - 2 * t);
                    if let Some(lead) = f.data.last_mut() {
                        *lead = -MInt::one();
                    }
                    if f.length() > 1 && t > 0 {
                        f[0] = MInt::zero();
                    }
                    let mut values: Vec<_> = points.iter().map(|&x| f.eval(x)).collect();
                    for y in &mut values[..t] {
                        *y += MInt::one();
                    }
                    let f = f.trimmed();
                    assert_eq!(
                        FormalPowerSeries::interpolate_with_errors(&points, &values, t),
                        f
                    );
                    if t > 1 {
                        values[0] -= MInt::one();
                        assert_eq!(
                            FormalPowerSeries::interpolate_with_errors(&points, &values, t),
                            f
                        );
                    }
                    if t == 128 {
                        // The first quotient has degree t, equal to the transform length.
                        for (&x, y) in points[..t].iter().zip(&mut values) {
                            *y = points[t..].iter().fold(MInt::one(), |y, &z| y * (x - z));
                            *y += f.eval(x);
                        }
                        assert_eq!(
                            FormalPowerSeries::interpolate_with_errors(&points, &values, t),
                            f
                        );
                    }
                }
            }
        }
        let lengths = sample_usize(&mut Xorshift::default(), 8, 0..=260, 8);
        check::<Modulo998244353, Convolve998244353>(lengths.iter().copied());
        check::<Modulo1000000009, MIntConvolve<Modulo1000000009>>(lengths);
        // The entire field, beyond the maximum transform length of 64.
        check::<Modulo<193>, Convolve<Modulo<193>>>([193]);
    }
}
