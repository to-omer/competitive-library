use super::{ConvolveSteps, One, Zero};
use std::{
    collections::VecDeque,
    fmt::Debug,
    iter::zip,
    ops::{AddAssign, Div, Index, Mul, Sub},
    slice::SliceIndex,
};

/// Online series operations over a commutative ring. Each input can depend on
/// previous outputs. Use `push` for two streams, `with_fixed_factor` when one
/// factor is known, and `square` for identical factors. With FFT or NTT, n
/// outputs take O(n log² n) time and O(n) space. For known inputs, prefer
/// the faster batch operations on `C::convolve` or `FormalPowerSeries`.
///
/// Transforms use powers of two up to `n.next_power_of_two()`. Lengths beyond
/// `C::MAX_CYCLIC_LEN` use `C::convolve` and may take longer. For CRT modulo m,
/// each reconstructed coefficient must be less than the product of the CRT
/// primes. It suffices that `(n.next_power_of_two() / 2) * (m - 1)²` is smaller.
pub struct RelaxedConvolution<T, C>
where
    C: ConvolveSteps<T = Vec<T>>,
{
    len: usize,
    c: Vec<T>,
    inputs: Option<Box<Inputs<T, C::F>>>,
}

impl<T, C> Debug for RelaxedConvolution<T, C>
where
    T: Debug,
    C: ConvolveSteps<T = Vec<T>>,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelaxedConvolution")
            .field("c", &&self[..])
            .finish()
    }
}

impl<T, C> Default for RelaxedConvolution<T, C>
where
    C: ConvolveSteps<T = Vec<T>>,
{
    fn default() -> Self {
        Self {
            len: 0,
            c: Vec::new(),
            inputs: None,
        }
    }
}

const BLOCK: usize = 32;

impl<T, C> RelaxedConvolution<T, C>
where
    T: Clone + Zero + AddAssign + Mul<Output = T>,
    C: ConvolveSteps<T = Vec<T>>,
{
    /// Appends a coefficient of each factor and returns the next product
    /// coefficient. Indexing exposes the entire prefix returned so far.
    pub fn push(&mut self, x: T, y: T) -> T {
        self.push_inner(x, Some(y), None)
    }

    /// Returns a function taking successive coefficients of f and yielding a * f.
    /// Coefficients beyond the end of a are zero.
    pub fn with_fixed_factor(a: &[T]) -> impl FnMut(T) -> T {
        let mut b = Vec::new();
        let mut c = Vec::new();
        let mut fa = Vec::new();
        let mut small: [T; BLOCK] = std::array::from_fn(|_| T::zero());
        let mut tail: [T; BLOCK] = std::array::from_fn(|_| T::zero());
        let mut i = 0;
        move |x| {
            if a.len() == 1 {
                return a[0].clone() * x;
            }
            if a.len() < 8 {
                if i == BLOCK {
                    tail.rotate_left(BLOCK - a.len());
                    i = a.len();
                }
                tail[i] = x;
                i += 1;
                let mut z = T::zero();
                for j in 0..i.min(a.len()) {
                    z += a[j].clone() * tail[i - 1 - j].clone();
                }
                return z;
            }
            if i < BLOCK {
                Self::add_scaled(&mut small[i..], a, &x);
                tail[i] = x;
                i += 1;
                return small[i - 1].clone();
            }
            if b.is_empty() && c.is_empty() {
                b.extend_from_slice(&tail);
                c.resize(BLOCK, T::zero());
            }
            let mut n = b.len();
            if n != 0 && n.is_multiple_of(BLOCK) {
                let d = n & n.wrapping_neg();
                let z = Self::middle(a, &b, d, &mut fa);
                if d >= a.len() {
                    // No older input can contribute after the next d outputs.
                    b.clear();
                    c = z;
                    n = 0;
                } else if c.len() == n {
                    c.extend(z);
                } else {
                    for (s, y) in zip(&mut c[n..], z) {
                        *s += y;
                    }
                }
            }
            let end = n + BLOCK - n % BLOCK;
            Self::add_scaled(&mut c[n..end], a, &x);
            b.push(x);
            c[n].clone()
        }
    }

    /// Returns a function taking successive coefficients of f and yielding f².
    pub fn square() -> impl FnMut(T) -> T {
        let mut c = Self::default();
        let mut first: [T; 2 * BLOCK] = std::array::from_fn(|_| T::zero());
        move |x| c.push_inner(x, None, Some(&mut first))
    }

    /// Returns a function taking (f_i, g_i) and yielding (f/g)_i. g_0 must be a unit.
    pub fn div() -> impl FnMut(T, T) -> T
    where
        T: One + PartialEq + Sub<Output = T> + Div<Output = T>,
    {
        let mut product = Self::product();
        let mut prev = None;
        let mut inv = T::one();
        move |x, y: T| {
            let z = if let Some(p) = prev.take() {
                x - product(y, p)
            } else {
                if !y.is_one() {
                    inv = T::one() / y;
                }
                x
            } * inv.clone();
            prev = Some(z.clone());
            z
        }
    }

    /// Returns a function taking successive coefficients of f and yielding 1/f.
    /// The constant coefficient must be a unit.
    pub fn inv() -> impl FnMut(T) -> T
    where
        T: One + PartialEq + Sub<Output = T> + Div<Output = T>,
    {
        let mut div = Self::div();
        let mut x = T::one();
        move |y| div(std::mem::replace(&mut x, T::zero()), y)
    }

    /// Returns the coefficients of exp(f) online, for f_0 = 0.
    /// For exp, log and pow, T represents residues modulo m, with -1 converting
    /// to m - 1 as usize. To compute through degree d, 1 through d must be
    /// invertible modulo m.
    pub fn exp() -> impl FnMut(T) -> T
    where
        T: One + PartialEq + From<usize> + Into<usize> + Sub<Output = T>,
    {
        let mut product = Self::product();
        let mut degrees = Self::degrees();
        let mut prev = None;
        move |x: T| {
            let z = if let Some(p) = prev.take() {
                let (i, inv) = degrees();
                product(x * i, p) * inv
            } else {
                assert!(x.is_zero());
                T::one()
            };
            prev = Some(z.clone());
            z
        }
    }

    /// Returns the coefficients of log(f/f_0) online. The constant coefficient
    /// must be invertible, as must 1 through the requested degree modulo m.
    pub fn log() -> impl FnMut(T) -> T
    where
        T: One + PartialEq + From<usize> + Into<usize> + Sub<Output = T> + Div<Output = T>,
    {
        let mut derivative = Self::log_derivative();
        let mut degrees = Self::degrees();
        let mut scale: Option<T> = None;
        move |x: T| {
            let Some(v) = &scale else {
                scale = Some(if x.is_one() { T::one() } else { T::one() / x });
                return T::zero();
            };
            let (i, inv) = degrees();
            derivative(x * v.clone(), i) * inv
        }
    }

    /// Returns the coefficients of f^k online (including 0^0 = 1). For k > 1,
    /// the first nonzero coefficient must be invertible. The degree bound
    /// for modular inverses counts from the first nonzero output.
    pub fn pow(k: usize) -> impl FnMut(T) -> T
    where
        T: One + PartialEq + From<usize> + Into<usize> + Sub<Output = T> + Div<Output = T>,
    {
        let mut derivative = Self::log_derivative();
        let mut product = Self::product();
        let mut degrees = Self::degrees();
        let mut delay = VecDeque::new();
        let mut skip = 0usize;
        let mut scale = T::one();
        let mut prev = None;
        let exponent = T::from(k);
        move |x: T| {
            if k == 0 {
                return prev.replace(T::zero()).unwrap_or_else(T::one);
            }
            if k == 1 {
                return x;
            }
            if prev.is_none() && delay.is_empty() && x.is_zero() {
                skip = skip.saturating_add(k - 1);
                return T::zero();
            }
            // A leading x^s delays the normalized input by (k - 1)s terms.
            let x = if skip == 0 {
                x
            } else {
                delay.push_back(x);
                if delay.len() <= skip {
                    return T::zero();
                }
                delay.pop_front().unwrap()
            };
            let z = if let Some(p) = prev.take() {
                let (i, inv) = degrees();
                let d = derivative(x * scale.clone(), i);
                product(exponent.clone() * d, p) * inv
            } else {
                let mut p = T::one();
                if !x.is_one() {
                    scale = T::one() / x.clone();
                    let mut t = x;
                    let mut m = k;
                    while m > 0 {
                        if m & 1 != 0 {
                            p = p * t.clone();
                        }
                        m >>= 1;
                        t = t.clone() * t;
                    }
                }
                p
            };
            prev = Some(z.clone());
            z
        }
    }

    // f (log f)' = f'. The constant coefficient of f has already been consumed.
    fn log_derivative() -> impl FnMut(T, T) -> T
    where
        T: Sub<Output = T>,
    {
        let mut product = Self::product();
        let mut prev = None;
        move |x: T, i| {
            let mut z = x.clone() * i;
            if let Some((y, p)) = prev.take() {
                z = z - product(y, p);
            }
            prev = Some((x, z.clone()));
            z
        }
    }

    fn degrees() -> impl FnMut() -> (T, T)
    where
        T: One + From<usize> + Into<usize> + Sub<Output = T>,
    {
        let m = (T::zero() - T::one()).into() + 1;
        let mut table = Vec::<T>::new();
        let mut first: [T; BLOCK] = std::array::from_fn(|_| T::one());
        let mut i = 0;
        move || {
            i += 1;
            // For i > 1, i^(-1) = -floor(m / i) * (m % i)^(-1) modulo m.
            let z = if i == 1 {
                T::one()
            } else {
                let r = m % i;
                let prev = if r < BLOCK {
                    &first[r]
                } else {
                    &table[r - BLOCK]
                };
                T::from(m - m / i) * prev.clone()
            };
            if i < BLOCK {
                first[i] = z.clone();
            } else {
                table.push(z.clone());
            }
            (T::from(i), z)
        }
    }

    fn product() -> impl FnMut(T, T) -> T {
        let mut c = Self::default();
        let mut first: [T; 3 * BLOCK] = std::array::from_fn(|_| T::zero());
        move |x, y| c.push_inner(x, Some(y), Some(&mut first))
    }

    fn push_inner(&mut self, x: T, y: Option<T>, first: Option<&mut [T]>) -> T {
        let n = self.len;
        self.len += 1;
        let limit = if first.is_some() { BLOCK } else { 8 };
        let outputs = (2 * limit).min(BLOCK);
        if n < limit {
            // The first k inputs on both sides can contribute to 2k - 1 outputs.
            // Streams without indexing keep a full block on the stack instead.
            let buf = first.unwrap_or_else(|| {
                if n == 0 {
                    self.c.resize(outputs + 2 * limit, T::zero());
                }
                &mut self.c
            });
            let (c, ab) = buf.split_at_mut(outputs);
            let (a, b) = ab.split_at_mut(limit);
            Self::add_product(&mut c[n..], &a[..n], b, &x, y.as_ref());
            if let Some(y) = y {
                b[n] = y;
            }
            a[n] = x;
            return c[n].clone();
        }
        if n == limit {
            let buf = first.as_deref().unwrap_or(&self.c);
            let (a, b) = buf[outputs..].split_at(limit);
            let capacity = BLOCK.max(2 * n);
            let mut inputs = Box::new(Inputs {
                a: Vec::with_capacity(capacity),
                b: Vec::with_capacity(if b.is_empty() { 0 } else { capacity }),
                fa: Vec::new(),
                fb: Vec::new(),
            });
            inputs.a.extend_from_slice(a);
            inputs.b.extend_from_slice(b);
            self.inputs = Some(inputs);
            self.c.truncate(outputs);
            self.c.resize(BLOCK, T::zero());
        }
        let inputs = self.inputs.as_mut().unwrap();
        if n.is_multiple_of(BLOCK) {
            Self::extend_block(inputs, &mut self.c, n, y.is_none());
        }
        let end = n + BLOCK - n % BLOCK;
        let out = &mut self.c[n..end];
        Self::add_product(out, &inputs.a, &inputs.b, &x, y.as_ref());
        if let Some(y) = y {
            inputs.b.push(y);
        }
        inputs.a.push(x);
        self.c[n].clone()
    }

    fn add_product(out: &mut [T], a: &[T], b: &[T], x: &T, y: Option<&T>) {
        if let Some(y) = y {
            Self::add_scaled(out, a, y);
            Self::add_scaled(out, &b[..a.len()], x);
        } else {
            let mut dbl = x.clone();
            dbl += x.clone();
            Self::add_scaled(out, a, &dbl);
        }
        if a.len() < out.len() {
            out[a.len()] += x.clone() * y.unwrap_or(x).clone();
        }
    }

    fn add_scaled(out: &mut [T], a: &[T], x: &T) {
        for (s, y) in zip(out, a) {
            *s += y.clone() * x.clone();
        }
    }

    fn extend_block(inputs: &mut Inputs<T, C::F>, c: &mut Vec<T>, n: usize, square: bool) {
        let d = n & n.wrapping_neg();
        let b = if square { &inputs.a } else { &inputs.b };
        if n == d {
            if 2 * d > C::MAX_CYCLIC_LEN {
                c.extend(Self::convolve_high(&inputs.a, b, d));
            } else if square {
                c.extend(C::square(inputs.a.clone(), 2 * d).into_iter().skip(d));
            } else {
                let mut f = C::transform(inputs.a.clone(), 2 * d);
                C::multiply(&mut f, &C::transform(b.clone(), 2 * d));
                c.extend(C::inverse_transform_high(f, d, 2 * d));
            }
        } else {
            // Only the newest d inputs are missing from [n,n+d).
            // Their two products are disjoint since n >= 3d.
            let z = Self::middle(&inputs.a, b, d, &mut inputs.fa);
            let out = &mut c[n..n + d];
            if square {
                for (s, v) in zip(out, z) {
                    *s += v.clone();
                    *s += v;
                }
            } else {
                let w = Self::middle(b, &inputs.a, d, &mut inputs.fb);
                for ((s, v), u) in zip(zip(out, z), w) {
                    *s += v;
                    *s += u;
                }
            }
        }
    }

    fn middle(a: &[T], b: &[T], d: usize, fa: &mut Vec<C::F>) -> Vec<T> {
        let a = &a[..a.len().min(2 * d)];
        let b = &b[b.len() - d..];
        if 2 * d > C::MAX_CYCLIC_LEN {
            return Self::convolve_high(a, b, d);
        }
        let k = (d / BLOCK).trailing_zeros() as usize;
        if k == fa.len() {
            fa.push(C::transform(a.to_vec(), 2 * d));
        }
        // Terms wrapping modulo x^(2d)-1 only affect the discarded low half.
        let mut g = C::transform(b.to_vec(), 2 * d);
        C::multiply(&mut g, &fa[k]);
        C::inverse_transform_high(g, d, 2 * d)
    }

    fn convolve_high(a: &[T], b: &[T], d: usize) -> Vec<T> {
        let mut z = C::convolve(a.to_vec(), b.to_vec());
        z.resize(2 * d, T::zero());
        z.drain(..d);
        z
    }
}

impl<T, C, I> Index<I> for RelaxedConvolution<T, C>
where
    C: ConvolveSteps<T = Vec<T>>,
    I: SliceIndex<[T]>,
{
    type Output = <I as SliceIndex<[T]>>::Output;
    fn index(&self, index: I) -> &Self::Output {
        &self.c[..self.len][index]
    }
}

struct Inputs<T, F> {
    a: Vec<T>,
    b: Vec<T>,
    fa: Vec<F>,
    fb: Vec<F>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        math::{Convolve998244353, ConvolveRealFft, MIntConvolve},
        num::{
            mint_basic::{MInt1000000007, Modulo1000000007},
            montgomery::MInt998244353 as M,
        },
        tools::{
            Xorshift,
            testutil::{exhaustive_sequences, sequence_cases},
        },
    };

    type R = RelaxedConvolution<M, Convolve998244353>;

    fn inputs(rng: &mut Xorshift, max: usize) -> impl Iterator<Item = Vec<M>> {
        sequence_cases(rng, 0..=M::get_mod() - 1, 0..=max)
            .chain(exhaustive_sequences([0, 1, 2], 0..=5))
            .map(|v| v.into_iter().map(M::from).collect())
    }

    fn coefficient(a: &[M], b: &[M], n: usize) -> M {
        (0..=n).map(|i| a[i] * b[n - i]).sum()
    }

    #[test]
    fn test_relaxed_convolution() {
        let mut rng = Xorshift::default();
        for a in inputs(&mut Xorshift::default(), 2049) {
            let mut b = Vec::new();
            let mut c = R::default();
            let mut expected = Vec::new();
            let mut prev = M::zero();
            for (i, &x) in a.iter().enumerate() {
                let y: M = rng.random(..);
                b.push(y + prev);
                prev = c.push(x, b[i]);
                expected.push(coefficient(&a, &b, i));
                assert_eq!(prev, expected[i]);
            }
            assert_eq!(c[..], expected);
        }
    }

    #[test]
    fn test_fixed_factor() {
        let mut rng = Xorshift::default();
        for a in inputs(&mut Xorshift::default(), 1025) {
            let mut product = R::with_fixed_factor(&a);
            let mut b = Vec::new();
            let mut prev = M::zero();
            for i in 0..3 * a.len().max(BLOCK) + 1 {
                let y: M = rng.random(..);
                b.push(y + prev);
                prev = product(b[i]);
                let expected: M = a.iter().zip(b.iter().rev()).map(|(x, y)| *x * *y).sum();
                assert_eq!(prev, expected);
            }
        }
    }

    #[test]
    fn test_square() {
        let mut rng = Xorshift::default();
        for f in sequence_cases(&mut rng, -1000i64..=1000, 0..=2049) {
            let mut square = RelaxedConvolution::<i64, ConvolveRealFft>::square();
            for (i, &x) in f.iter().enumerate() {
                let expected: i64 = (0..=i).map(|j| f[j] * f[i - j]).sum();
                assert_eq!(square(x), expected);
            }
        }
    }

    #[test]
    fn test_div() {
        let mut rng = Xorshift::default();
        for (j, f) in inputs(&mut Xorshift::default(), 2049).enumerate() {
            let mut div = R::div();
            let mut g = Vec::new();
            let mut h = Vec::new();
            for (i, &x) in f.iter().enumerate() {
                g.push(if i > 0 {
                    rng.random(..)
                } else if j % 2 == 0 {
                    M::one()
                } else {
                    M::from(rng.random(1..M::get_mod()))
                });
                h.push(div(x, g[i]));
                assert_eq!(coefficient(&g, &h, i), x);
            }
        }
    }

    #[test]
    fn test_inv() {
        for mut f in inputs(&mut Xorshift::default(), 2049) {
            let mut inv = R::inv();
            let mut g = Vec::new();
            if let Some(x) = f.first_mut().filter(|x| x.is_zero()) {
                *x = M::one();
            }
            for (i, &x) in f.iter().enumerate() {
                g.push(inv(x));
                assert_eq!(coefficient(&f, &g, i), M::from(usize::from(i == 0)));
            }
        }
    }

    #[test]
    fn test_exp() {
        for f in inputs(&mut Xorshift::default(), 2049) {
            let mut exp = R::exp();
            let mut df = Vec::new();
            let mut g = Vec::new();
            for (i, &x) in f.iter().enumerate() {
                df.push(x * M::from(i));
                g.push(exp(if i == 0 { M::zero() } else { x }));
                if i == 0 {
                    assert_eq!(g[0], M::one());
                } else {
                    assert_eq!(g[i] * M::from(i), coefficient(&df, &g, i));
                }
            }
        }
    }

    #[test]
    fn test_log() {
        for mut f in inputs(&mut Xorshift::default(), 2049) {
            let mut log = R::log();
            let mut dg = Vec::new();
            if let Some(x) = f.first_mut().filter(|x| x.is_zero()) {
                *x = M::one();
            }
            for (i, &x) in f.iter().enumerate() {
                let y = log(x);
                if i == 0 {
                    assert_eq!(y, M::zero());
                }
                dg.push(y * M::from(i));
                assert_eq!(coefficient(&f, &dg, i), x * M::from(i));
            }
        }
    }

    #[test]
    fn test_pow() {
        for mut f in inputs(&mut Xorshift::default(), 513) {
            let n = f.len();
            for zeros in [0, 1, 3] {
                f[..zeros.min(n)].fill(M::zero());
                let mut g = vec![M::zero(); n];
                if n > 0 {
                    g[0] = M::one();
                }
                for k in 0..=5 {
                    let actual: Vec<_> = f.iter().copied().map(R::pow(k)).collect();
                    assert_eq!(actual, g);
                    if k < 5 {
                        g = (0..n).map(|i| coefficient(&f, &g, i)).collect();
                    }
                }
            }
        }
        let mut shifted = R::pow(usize::MAX / 2 + 2);
        for x in [M::zero(), M::zero(), M::one()] {
            assert_eq!(shifted(x), M::zero());
        }
        let mut shifted =
            RelaxedConvolution::<MInt1000000007, MIntConvolve<Modulo1000000007>>::pow(usize::MAX);
        let mut pow =
            RelaxedConvolution::<MInt1000000007, MIntConvolve<Modulo1000000007>>::pow(usize::MAX);
        let mut binom = MInt1000000007::one();
        for i in 0..=512 {
            assert_eq!(shifted(MInt1000000007::from(i)), MInt1000000007::zero());
            let x = MInt1000000007::from(usize::from(i < 2));
            assert_eq!(pow(x), binom);
            binom *= MInt1000000007::from(usize::MAX - i) / MInt1000000007::from(i + 1);
        }
    }

    #[test]
    fn test_short_ntt() {
        use crate::{
            math::{Convolve, number_theoretic_transform::Montgomery32NttModulus},
            num::{MInt, montgomery::MontgomeryReduction32},
        };
        struct Mod<const P: u32>;
        impl<const P: u32> MontgomeryReduction32 for Mod<P> {
            const MOD: u32 = P;
        }
        impl<const P: u32> Montgomery32NttModulus for Mod<P> {}
        type Ntt = RelaxedConvolution<MInt<Mod<257>>, Convolve<Mod<257>>>;
        type Crt = Convolve<(Mod<257>, (Mod<257>, Mod<7681>, Mod<40961>))>;

        let a: Vec<_> = Xorshift::default().random_iter(..).take(1025).collect();
        let mut c = Ntt::default();
        let mut crt = RelaxedConvolution::<_, Crt>::default();
        let mut square = Ntt::square();
        let mut fixed = Ntt::with_fixed_factor(&a[..257]);
        for (i, &x) in a.iter().enumerate() {
            let terms = (0..=i).map(|j| a[j] * a[i - j]);
            let expected: MInt<Mod<257>> = terms.clone().sum();
            assert_eq!(c.push(x, x), expected);
            assert_eq!(crt.push(x, x), expected);
            assert_eq!(square(x), expected);
            assert_eq!(fixed(x), terms.take(257).sum());
        }
    }
}
