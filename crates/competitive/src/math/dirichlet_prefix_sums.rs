use super::{AbelianGroup, Invertible, PrimeList, ProductSum, Ring, Zero};
use std::ops::{Index, IndexMut};

/// Inclusive prefix sums of an arithmetic function at the distinct quotients `n / i`,
/// stored in increasing order of the quotient.
#[derive(Debug, Clone)]
pub struct DirichletPrefixSums<T> {
    n: u64,
    root: usize,
    data: Vec<T>,
}

impl<T> DirichletPrefixSums<T> {
    /// Iterates over the distinct quotients of a positive `n` in increasing order.
    pub fn quotients(n: u64) -> impl DoubleEndedIterator<Item = u64> {
        assert!(n > 0);
        let root = n.isqrt();
        let large = n / (root + 1);
        (1..=root).chain((1..=large).rev().map(move |d| n / d))
    }

    pub fn from_fn(n: u64, f: impl FnMut(u64) -> T) -> Self {
        Self {
            n,
            root: n.isqrt() as usize,
            data: Self::quotients(n).map(f).collect(),
        }
    }

    /// Takes one prefix sum per distinct quotient of positive `n`, in increasing order.
    pub fn from_vec(n: u64, data: Vec<T>) -> Self {
        assert!(n > 0);
        let root = n.isqrt();
        assert_eq!(data.len() as u64, root + n / (root + 1));
        Self {
            n,
            root: root as usize,
            data,
        }
    }

    pub fn zeros(n: u64) -> Self
    where
        T: Zero,
    {
        Self::from_fn(n, |_| T::zero())
    }

    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    /// Returns the position of a member of the quotient set in ascending order.
    pub fn quotient_index(&self, value: u64) -> usize {
        if value <= self.root as u64 {
            assert!(value > 0);
            value as usize - 1
        } else {
            let d = self.n / value;
            assert!(d != 0 && self.n / d == value, "value is not a quotient");
            self.data.len() - d as usize
        }
    }

    pub fn map<U>(&self, f: impl FnMut(&T) -> U) -> DirichletPrefixSums<U> {
        DirichletPrefixSums {
            n: self.n,
            root: self.root,
            data: self.data.iter().map(f).collect(),
        }
    }

    /// Converts inclusive prefix sums of a completely multiplicative function to prime sums.
    /// `mul(weight, sum)` multiplies a function value by a sum in the coefficient ring.
    pub fn prime_prefix_sums<G>(mut self, mul: impl Fn(&T, &T) -> T) -> Self
    where
        T: Clone,
        G: AbelianGroup<T = T>,
    {
        let one = self.data[0].clone();
        for x in &mut self.data {
            G::rinv_operate_assign(x, &one);
        }
        self.sieve::<G, true>(0, &mul, |_, _, first, previous| mul(first, previous));
        self
    }

    /// Converts prime sums to inclusive prefix sums of a multiplicative function.
    /// `prime_power(p, e)` supplies its value at prime powers with `e >= 2`.
    pub fn multiplicative_prefix_sums<R>(
        mut self,
        mut prime_power: impl FnMut(u64, u32) -> T,
    ) -> Self
    where
        T: Clone,
        R: Ring<T = T, Additive: Invertible>,
    {
        self.sieve::<R::Additive, false>(0, R::mul, |p, e, _, _| prime_power(p, e));
        let one = R::one();
        for x in &mut self.data {
            R::add_assign(x, &one);
        }
        self
    }

    /// Returns the multiplicative prefix sum at `n` from prime sums and the values
    /// `prime_power(p, e)` at prime powers with `e >= 2`.
    pub fn multiplicative_sum<R>(mut self, mut prime_power: impl FnMut(u64, u32) -> T) -> T
    where
        T: Clone,
        R: Ring<T = T, Additive: Invertible>,
    {
        let cutoff = self.root.isqrt().isqrt().min(43);
        let powers: Vec<Vec<_>> = PrimeList::new(cutoff as u32)
            .primes()
            .map(|p| {
                let p = u64::from(p);
                let i = p as usize - 1;
                let mut values = vec![(p, R::sub(&self.data[i], &self.data[i - 1]))];
                let mut power = p;
                while power <= self.n / p {
                    power *= p;
                    values.push((power, prime_power(p, values.len() as u32 + 1)));
                }
                values
            })
            .collect();
        self.sieve::<R::Additive, false>(cutoff, R::mul, |p, e, _, _| prime_power(p, e));
        self.smooth_sum::<R>(&powers, 1, self.n, cutoff, &self.data[cutoff - 1])
    }

    /// Converts inclusive prefix sums of `f` (`self`) and `g` (`rhs`) for the same `n`
    /// to those of `f * g`, multiplying coefficients of `f` from the left.
    /// Uses $O(n^{2/3})$ ring operations.
    pub fn dirichlet_convolve<R>(&self, rhs: &Self) -> Self
    where
        T: Clone,
        R: Ring<T = T, Additive: Invertible>,
    {
        assert_eq!(self.n, rhs.n);
        #[cfg(target_arch = "x86_64")]
        if let Some(result) = self.modular_prefixes::<R, false>(&rhs.data) {
            return result;
        }
        let f = self.dense_coefficients::<R>();
        let g = rhs.dense_coefficients::<R>();
        let mut result = vec![R::zero(); self.root];
        for (i, weight) in g.iter().enumerate() {
            let cells = result[i..].iter_mut().step_by(i + 1);
            for (cell, left) in cells.zip(&f) {
                R::add_assign(cell, &R::mul(left, weight));
            }
        }
        for i in 1..self.root {
            result[i] = R::add(&result[i - 1], &result[i]);
        }
        self.dirichlet_prefixes::<R>(DirichletOperand::Factor(rhs), f, g, result)
    }

    /// Converts inclusive prefix sums of `f` to those of its Dirichlet inverse
    /// in $O(n^{2/3})$ ring operations.
    /// `first_inverse` must be the two-sided multiplicative inverse of `self[1]`.
    pub fn dirichlet_inverse<R>(&self, first_inverse: T) -> Self
    where
        T: Clone,
        R: Ring<T = T, Additive: Invertible>,
    {
        #[cfg(target_arch = "x86_64")]
        if let Some(result) = self.modular_prefixes::<R, true>(std::slice::from_ref(&first_inverse))
        {
            return result;
        }
        let f = self.dense_coefficients::<R>();
        let mut g = vec![R::zero(); self.root];
        g[0] = first_inverse.clone();
        let mut result = Vec::with_capacity(self.data.len());
        let mut sum = R::zero();
        for i in 1..=self.root {
            let (weight, rest) = g[i - 1..].split_first_mut().unwrap();
            if i > 1 {
                *weight = R::mul(&first_inverse, &R::neg(weight));
            }
            let cells = rest.iter_mut().skip(i - 1).step_by(i);
            for (cell, left) in cells.zip(&f[1..]) {
                R::add_assign(cell, &R::mul(left, weight));
            }
            R::add_assign(&mut sum, weight);
            result.push(sum.clone());
        }
        self.dirichlet_prefixes::<R>(DirichletOperand::Inverse(first_inverse), f, g, result)
    }

    fn smooth_sum<R>(
        &self,
        powers: &[Vec<(u64, T)>],
        d: u64,
        limit: u64,
        cutoff: usize,
        before: &T,
    ) -> T
    where
        R: Ring<T = T, Additive: Invertible>,
    {
        let mut sum = R::one();
        if limit > cutoff as u64 {
            let i = if limit <= self.root as u64 {
                limit as usize - 1
            } else {
                self.data.len() - d as usize
            };
            R::add_assign(&mut sum, &R::sub(&self.data[i], before));
        }
        for (j, powers_of_p) in powers.iter().enumerate() {
            if powers_of_p[0].0 > limit {
                break;
            }
            for (power, weight) in powers_of_p {
                if *power > limit {
                    break;
                }
                let rest = self.smooth_sum::<R>(
                    &powers[j + 1..],
                    d * power,
                    limit / power,
                    cutoff,
                    before,
                );
                R::add_assign(&mut sum, &R::mul(weight, &rest));
            }
        }
        sum
    }

    fn sieve<G, const REMOVE: bool>(
        &mut self,
        cutoff: usize,
        mul: impl Fn(&T, &T) -> T,
        mut next: impl FnMut(u64, u32, &T, &T) -> T,
    ) where
        T: Clone,
        G: AbelianGroup<T = T>,
    {
        let primes: Vec<_> = PrimeList::new(self.root as u32)
            .primes()
            .map(|p| {
                let i = p as usize - 1;
                (
                    u64::from(p),
                    G::rinv_operate(&self.data[i], &self.data[i - 1]),
                )
            })
            .collect();
        let fourth = self.root.isqrt();
        let small_problem = self.root <= 128;
        let dense = if small_problem {
            self.root
        } else {
            (fourth.isqrt() / 2).max(2)
        };
        let end = if small_problem {
            primes.len()
        } else {
            primes.partition_point(|x| x.0 <= fourth as u64)
        };
        let (small, large) = primes.split_at(end);
        if !REMOVE && !large.is_empty() {
            self.large_primes::<G, REMOVE>(large, &mul, &mut next);
        }
        let max_k = self.cofactor_limit(dense as u64 + 1);
        let mut least = Vec::new();
        let large_len = self.data.len() - self.root;
        let quotients: Vec<_> = (1..=large_len).map(|d| self.n / d as u64).collect();
        let mut powers = Vec::new();
        let bands = small.last().map_or(0, |x| x.0.ilog2());
        for i in 1..=bands {
            let shift = if REMOVE { i } else { bands + 1 - i };
            let first = 1u64 << shift;
            let start = small.partition_point(|x| x.0 < first || x.0 <= cutoff as u64);
            let end = small.partition_point(|x| x.0 < first * 2);
            if start >= end {
                continue;
            }
            let band = &small[start..end];
            if first <= dense as u64 {
                for i in 0..band.len() {
                    let (p, weight) = &band[if REMOVE { i } else { band.len() - 1 - i }];
                    powers.clear();
                    powers.push((*p, weight.clone()));
                    if !REMOVE {
                        while let Some((power, old)) = powers.last() {
                            if *power > self.n / p {
                                break;
                            }
                            powers
                                .push((power * p, next(*p, powers.len() as u32 + 1, weight, old)));
                        }
                    }
                    self.dense_prime::<G, REMOVE>(&powers, &quotients, &mul);
                }
            } else {
                if least.is_empty() {
                    // A composite cofactor up to sqrt(n) has a least prime factor smaller than 2^16.
                    least.resize(max_k + 1, u16::MAX);
                    for &(p, _) in small.iter().rev() {
                        if p * p <= max_k as u64 {
                            for k in (p as usize * p as usize..=max_k).step_by(p as usize) {
                                least[k] = p as u16;
                            }
                        }
                    }
                }
                let mut groups = band.chunks(32);
                while let Some(batch) = if REMOVE {
                    groups.next()
                } else {
                    groups.next_back()
                } {
                    self.prime_band::<G, REMOVE>(batch, &least, &mul, &mut next);
                }
            }
        }
        if REMOVE && !large.is_empty() {
            self.large_primes::<G, REMOVE>(large, &mul, &mut next);
        }
    }

    fn dense_prime<G, const REMOVE: bool>(
        &mut self,
        powers: &[(u64, T)],
        quotients: &[u64],
        mul: &impl Fn(&T, &T) -> T,
    ) where
        T: Clone,
        G: AbelianGroup<T = T>,
    {
        let (p, weight) = &powers[0];
        let p = *p;
        let before = self.data[p as usize - if REMOVE { 2 } else { 1 }].clone();
        let len = self.data.len();
        let large = quotients.len();
        let delta = |v: &T, e: usize| {
            let mut x = mul(&powers[e].1, &G::rinv_operate(v, &before));
            if !REMOVE {
                G::operate_assign(&mut x, &powers[e + 1].1);
            }
            x
        };
        let last = (self.n / (p * p)).min(large as u64) as usize;
        let split = last.min(large / p as usize);
        let repeated = if REMOVE {
            0
        } else {
            (self.n / (p * p) / p).min(last as u64) as usize
        };
        for d in 1..=repeated {
            let q = quotients[d - 1];
            let mut x = G::unit();
            for (e, pair) in powers.windows(2).enumerate() {
                if pair[1].0 > q {
                    break;
                }
                let power = pair[0].0;
                let index = if power <= (large / d) as u64 {
                    len - d * power as usize
                } else {
                    (q / power) as usize - 1
                };
                G::operate_assign(&mut x, &delta(&self.data[index], e));
            }
            G::operate_assign(&mut self.data[len - d], &x);
        }
        for d in repeated + 1..=split {
            let x = delta(&self.data[len - d * p as usize], 0);
            update::<G, REMOVE>(&mut self.data[len - d], &x);
        }
        for d in repeated.max(split) + 1..=last {
            let q = quotients[d - 1];
            let v = q / p;
            let x = delta(&self.data[v as usize - 1], 0);
            update::<G, REMOVE>(&mut self.data[len - d], &x);
        }
        for v in (p..=self.root as u64 / p).rev() {
            let mut x = mul(
                weight,
                &G::rinv_operate(&self.data[v as usize - 1], &before),
            );
            if !REMOVE {
                G::operate_assign(&mut x, &powers[1].1);
                for e in 1..powers.len() - 1 {
                    if powers[e].0 > v {
                        break;
                    }
                    let index = (v / powers[e - 1].0) as usize - 1;
                    G::operate_assign(&mut x, &delta(&self.data[index], e));
                }
            }
            let from = (p * v) as usize - 1;
            let end = from.saturating_add(p as usize).min(self.root);
            for cell in &mut self.data[from..end] {
                update::<G, REMOVE>(cell, &x);
            }
        }
    }

    fn cofactor_limit(&self, prime: u64) -> usize {
        ((self.n / prime).isqrt() * 2).min(self.root as u64) as usize
    }

    fn prime_band<G, const REMOVE: bool>(
        &mut self,
        primes: &[(u64, T)],
        least: &[u16],
        mul: &impl Fn(&T, &T) -> T,
        next: &mut impl FnMut(u64, u32, &T, &T) -> T,
    ) where
        T: Clone,
        G: AbelianGroup<T = T>,
    {
        let first = primes[0].0;
        let rough = if REMOVE {
            first
        } else {
            primes.last().unwrap().0 + 1
        };
        let max_k = self.cofactor_limit(first);
        let keys = (rough as usize..=max_k)
            .filter(|&k| least[k] == u16::MAX || u64::from(least[k]) >= rough)
            .map(|k| {
                (
                    k as u64,
                    G::rinv_operate(&self.data[k - 1], &self.data[k - 2]),
                )
            })
            .collect();
        let offset = self.ceiling_index(first * first);
        let mut band = PrimeBand {
            input: self,
            rough,
            max_k,
            keys,
            offset,
            difference: vec![G::unit(); self.data.len() - offset],
            high: Vec::new(),
        };
        // Removing a block uses its squarefree Möbius weights. Inserting it uses all its prime powers.
        band.products::<G, REMOVE>(primes, 1, self.n, None, mul, next);
        let PrimeBand {
            difference, high, ..
        } = band;
        let mut sum = G::unit();
        for (x, change) in self.data[offset..].iter_mut().zip(difference) {
            G::operate_assign(&mut sum, &change);
            G::operate_assign(x, &sum);
        }
        for (x, change) in self.data.iter_mut().rev().zip(high) {
            G::operate_assign(x, &change);
        }
    }

    fn ceiling_index(&self, x: u64) -> usize {
        if x <= self.root as u64 {
            x as usize - 1
        } else {
            self.data.len() - (self.n / x) as usize
        }
    }

    fn large_primes<G, const REMOVE: bool>(
        &mut self,
        primes: &[(u64, T)],
        mul: &impl Fn(&T, &T) -> T,
        next_weight: &mut impl FnMut(u64, u32, &T, &T) -> T,
    ) where
        T: Clone,
        G: AbelianGroup<T = T>,
    {
        let n = self.n;
        let root = self.root;
        let len = self.data.len();
        let large = len - root;
        let lo = &self.data[..root];
        let first = primes[0].0;
        // Four primes above the fourth root exceed n, and a triple cannot contain a prime above the square root.
        let mut pairs = vec![G::unit(); large];
        let mut squares = Vec::with_capacity(primes.len());
        let mut explicit_end = primes.len();
        for (i, (p, weight)) in primes.iter().enumerate() {
            let p = *p;
            let m = n / p;
            let square = next_weight(p, 2, weight, weight);
            G::operate_assign(&mut pairs[(m / p) as usize - 1], &square);
            squares.push(square);
            while explicit_end > 0 && (explicit_end as u64) * primes[explicit_end - 1].0 > m {
                explicit_end -= 1;
            }
            if let Some(&(bound, _)) = primes.get(explicit_end.max(i + 1)) {
                let split = (m / root as u64) as usize;
                let end = (m / bound) as usize;
                G::operate_assign(&mut pairs[split - 1], &mul(weight, &lo[root - 1]));
                G::rinv_operate_assign(&mut pairs[end - 1], &mul(weight, &lo[bound as usize - 2]));
            }
            for (q, other_weight) in &primes[i + 1..explicit_end.max(i + 1)] {
                G::operate_assign(&mut pairs[(m / q) as usize - 1], &mul(weight, other_weight));
            }
        }
        for i in (1..pairs.len()).rev() {
            pairs[i - 1] = G::operate(&pairs[i - 1], &pairs[i]);
        }
        explicit_end = primes.len();
        for (i, (p, weight)) in primes.iter().enumerate() {
            let m = n / p;
            while explicit_end > 0 && (explicit_end as u64) * primes[explicit_end - 1].0 > m {
                explicit_end -= 1;
            }
            let Some(&(bound, _)) = primes.get(explicit_end.max(i + 1)) else {
                continue;
            };
            let split = (m / root as u64) as usize;
            for d in split + 1..=(m / bound) as usize {
                let q = (m / d as u64) as usize;
                let x = &lo[q - 1];
                G::operate_assign(&mut pairs[d - 1], &mul(weight, x));
            }
        }
        let mut triples = vec![G::unit(); (n / first / first / first) as usize];
        for (i, (p, weight)) in primes.iter().enumerate() {
            if *p > n / p / p {
                break;
            }
            let cube = next_weight(*p, 3, weight, &squares[i]);
            let m = n / p;
            let mut end = primes.partition_point(|x| x.0 <= m.isqrt());
            for d in 1..=(m / p / p) as usize {
                let v = m / d as u64;
                while primes[end - 1].0 * primes[end - 1].0 > v {
                    end -= 1;
                }
                let prefix = i + 1 < end - (i + 1);
                let partners = if prefix { 0..i + 1 } else { i + 1..end };
                let mut sum = G::unit();
                for j in partners {
                    let (q, other_weight) = &primes[j];
                    let other = G::rinv_operate(&lo[(v / q) as usize - 1], &lo[*q as usize - 1]);
                    G::operate_assign(
                        &mut sum,
                        &G::operate(&mul(other_weight, &other), &squares[j]),
                    );
                }
                if prefix {
                    sum = G::rinv_operate(&pairs[d * *p as usize - 1], &sum);
                }
                let higher = G::rinv_operate(&lo[(v / p) as usize - 1], &lo[*p as usize - 1]);
                let x = G::operate(&mul(weight, &sum), &mul(&squares[i], &higher));
                G::operate_assign(&mut triples[d - 1], &G::operate(&x, &cube));
            }
        }
        for (x, t) in pairs.iter_mut().zip(triples) {
            G::operate_assign(x, &t);
        }
        let before = self.data[root - 1].clone();
        for i in 0..large {
            let d = if REMOVE { large - i } else { i + 1 };
            let mut total = pairs[d - 1].clone();
            for (p, weight) in primes {
                if *p > (large / d) as u64 {
                    break;
                }
                let other = G::rinv_operate(&self.data[len - d * *p as usize], &before);
                G::operate_assign(&mut total, &mul(weight, &other));
            }
            update::<G, REMOVE>(&mut self.data[len - d], &total);
        }
    }

    fn dense_coefficients<R>(&self) -> Vec<T>
    where
        T: Clone,
        R: Ring<T = T, Additive: Invertible>,
    {
        std::iter::once(self.data[0].clone())
            .chain(
                self.data[..self.root]
                    .windows(2)
                    .map(|p| R::sub(&p[1], &p[0])),
            )
            .collect()
    }

    fn dirichlet_prefixes<R>(
        &self,
        operand: DirichletOperand<'_, T>,
        f: Vec<T>,
        g: Vec<T>,
        mut result: Vec<T>,
    ) -> Self
    where
        T: Clone,
        R: Ring<T = T, Additive: Invertible>,
    {
        let root = self.root;
        let len = self.data.len();
        let large = len - root;
        let other = match &operand {
            DirichletOperand::Factor(rhs) => &rhs.data[..root],
            DirichletOperand::Inverse(_) => &result,
        };
        let prefixes: Vec<_> = self.data[..root]
            .iter()
            .cloned()
            .zip(other.iter().cloned())
            .map(|(a, b)| [a, b])
            .collect();
        let weights: Vec<_> = f.into_iter().zip(g).map(|(a, b)| [a, b]).collect();
        let [f1, g1] = &weights[0];
        let [pf, pg] = &prefixes[root - 1];
        let boundary = R::add(&R::mul(f1, pg), &R::mul(pf, g1));
        let mut running = match operand {
            DirichletOperand::Factor(_) => R::sub(&result[root - 1], &boundary),
            DirichletOperand::Inverse(_) => R::neg(&boundary),
        };
        R::add_assign(&mut running, &R::mul(f1, g1));
        result.resize(len, R::zero());
        let mut changes: Vec<_> = (0..large).map(|_| R::product_sum()).collect();
        let mut direct: Vec<_> = (0..large).map(|_| R::product_sum()).collect();
        let reciprocals: Vec<_> = (2..=root).map(|i| u64::MAX / i as u64 + 1).collect();
        // Block by d so the scattered updates to changes stay in cache.
        const BLOCK: usize = 16384;
        for lo in (1..=large).step_by(BLOCK) {
            let hi = lo.saturating_add(BLOCK - 1).min(large);
            for i in 2..=root {
                let m = self.n / i as u64;
                let split = m.isqrt() as usize;
                if i > split || m / (i as u64) < lo as u64 {
                    break;
                }
                let [fi, gi] = &weights[i - 1];
                if lo == 1 && i > root / i {
                    let d = (m / i as u64) as usize;
                    changes[d - 1].add_products([(fi, gi)]);
                    if i < d {
                        let [pf, pg] = &prefixes[d - 1];
                        direct[i - 1].add_products([(fi, pg), (pf, gi)]);
                    }
                }
                let first = (m / (hi as u64 + 1)).min(split as u64) as usize;
                let start = i.max(root / i).max(first) + 1;
                let last = (m / lo as u64).min(split as u64) as usize;
                let row = (m / (split as u64 + 1)) as usize;
                let mut total = std::mem::replace(&mut direct[i - 1], R::product_sum());
                // For i < j <= d = floor(n / (ij)), visit all three choices of
                // the output divisor together. The tie j = d belongs only to row i
                // and the difference array.
                let mut scatter = |j: usize, d: usize, distinct: bool| {
                    let [fj, gj] = &weights[j - 1];
                    let [pf, pg] = &prefixes[d - 1];
                    changes[d - 1].add_products([(fi, gj), (fj, gi)]);
                    total.add_products([(fj, pg), (pf, gj)]);
                    if distinct {
                        direct[j - 1].add_products([(fi, pg), (pf, gi)]);
                    }
                };
                let last = if start <= last && last > row {
                    scatter(last, last, false);
                    last - 1
                } else {
                    last
                };
                let fast = quotient_reciprocals(m, start, last, &reciprocals);
                for (j, &r) in (start..).zip(fast) {
                    scatter(j, quotient(m, r), true);
                }
                for j in start + fast.len()..=last {
                    scatter(j, (m / j as u64) as usize, true);
                }
                direct[i - 1] = total;
                if lo != 1 {
                    continue;
                }
                let [pf, pg] = &prefixes[split - 1];
                // Rows d <= row include these scattered pairs in their hyperbola sum.
                let counted = R::add(
                    &R::mul(fi, &R::sub(pg, &prefixes[i - 2][1])),
                    &R::mul(&R::sub(pf, &prefixes[i - 1][0]), gi),
                );
                R::sub_assign(&mut result[len - row], &counted);
            }
        }
        for (k, (change, mut sum)) in changes.into_iter().zip(direct).enumerate().rev() {
            let d = k + 1;
            let q = self.n / d as u64;
            let end = q.isqrt().min(q / (d as u64 + 1)) as usize;
            let upper = (root / d).min(end);
            R::add_assign(&mut running, &R::add(&change.finish(), &result[len - d]));
            let other = match &operand {
                DirichletOperand::Factor(rhs) => &rhs.data,
                DirichletOperand::Inverse(_) => &result,
            };
            for i in 2..=upper {
                let [fi, gi] = &weights[i - 1];
                let j = len - d * i;
                sum.add_products([(fi, &other[j]), (&self.data[j], gi)]);
            }
            let [pf, pg] = &prefixes[end - 1];
            let mut value = R::sub(&running, &R::mul(pf, pg));
            R::add_assign(&mut value, &sum.finish());
            R::add_assign(&mut value, &R::mul(&self.data[len - d], g1));
            result[len - d] = match &operand {
                DirichletOperand::Factor(rhs) => R::add(&value, &R::mul(f1, &rhs.data[len - d])),
                DirichletOperand::Inverse(inv) => R::mul(inv, &R::neg(&value)),
            };
        }
        Self {
            n: self.n,
            root,
            data: result,
        }
    }

    #[cfg(target_arch = "x86_64")]
    fn modular_prefixes<R, const INVERSE: bool>(&self, other: &[T]) -> Option<Self>
    where
        R: Ring<T = T, Additive: Invertible>,
    {
        if !is_x86_feature_detected!("avx2") || !is_x86_feature_detected!("bmi2") {
            return None;
        }
        // SAFETY: AVX2 and BMI2 were detected.
        let data = unsafe { modular::product::<R, INVERSE>(self.n, &self.data, other) }?;
        Some(Self {
            n: self.n,
            root: self.root,
            data,
        })
    }
}

impl DirichletPrefixSums<i128> {
    /// Mertens function at all distinct quotients of a positive `n`.
    pub fn mertens(n: u64) -> Self {
        let mut result = Self::zeros(n);
        let limit = result.root.max((n as f64).cbrt().powi(2) as usize);
        let mut mu = vec![-1i8; limit + 1];
        mu[1] = 1;
        for p in PrimeList::new(limit.isqrt() as u32).primes().rev() {
            let p = p as usize;
            // The last write to a composite uses its least prime factor.
            for k in (p..=limit / p).rev() {
                mu[p * k] = -mu[k];
            }
            for k in (p * p..=limit).step_by(p * p) {
                mu[k] = 0;
            }
        }
        let mut sum = 0;
        let mut i = 1;
        let len = result.data.len();
        for (index, x) in Self::quotients(n).enumerate() {
            if x <= limit as u64 {
                while i <= x as usize {
                    sum += i128::from(mu[i]);
                    i += 1;
                }
                result.data[index] = sum;
                continue;
            }
            // Split sum_{ab <= x} mu(a) = 1 along the two sides of the square.
            let root = x.isqrt() as usize;
            let mut v = 1 - i128::from(x) + root as i128 * result.data[root - 1];
            let d = len - index;
            for (j, &weight) in mu.iter().enumerate().take(root + 1).skip(2) {
                let q = x / j as u64;
                let k = if q <= result.root as u64 {
                    q as usize - 1
                } else {
                    len - d * j
                };
                v -= result.data[k] + i128::from(weight) * i128::from(q);
            }
            result.data[index] = v;
        }
        result
    }
}

struct PrimeBand<'a, T> {
    input: &'a DirichletPrefixSums<T>,
    rough: u64,
    max_k: usize,
    keys: Vec<(u64, T)>,
    offset: usize,
    difference: Vec<T>,
    high: Vec<T>,
}

impl<T> PrimeBand<'_, T> {
    fn products<G, const REMOVE: bool>(
        &mut self,
        primes: &[(u64, T)],
        product: u64,
        limit: u64,
        parent: Option<(&T, bool)>,
        mul: &impl Fn(&T, &T) -> T,
        next: &mut impl FnMut(u64, u32, &T, &T) -> T,
    ) where
        T: Clone,
        G: AbelianGroup<T = T>,
    {
        for (j, (p, w)) in primes.iter().enumerate() {
            if *p > limit {
                break;
            }
            let mut t = product;
            let mut m = limit;
            let mut weight = w.clone();
            let mut e = 1;
            loop {
                t *= p;
                m /= p;
                let (val, subtract) = match parent {
                    Some((x, negative)) => (mul(x, &weight), REMOVE && !negative),
                    None => (weight.clone(), REMOVE),
                };
                let prime = parent.is_none() && e == 1;
                if subtract {
                    self.term::<G, true>(t, m, &val, prime, mul);
                } else {
                    self.term::<G, false>(t, m, &val, prime, mul);
                }
                if *p > m {
                    break;
                }
                self.products::<G, REMOVE>(
                    &primes[j + 1..],
                    t,
                    m,
                    Some((&val, subtract)),
                    mul,
                    next,
                );
                if REMOVE {
                    break;
                }
                e += 1;
                weight = next(*p, e, w, &weight);
            }
        }
    }

    fn term<G, const SUB: bool>(
        &mut self,
        product: u64,
        limit: u64,
        weight: &T,
        prime: bool,
        mul: &impl Fn(&T, &T) -> T,
    ) where
        T: Clone,
        G: AbelianGroup<T = T>,
    {
        let input = self.input;
        let root = input.root as u64;
        let len = input.data.len();
        if !prime {
            let pos = if product <= root {
                product as usize - 1
            } else {
                len - limit as usize
            };
            update::<G, SUB>(&mut self.difference[pos - self.offset], weight);
        }
        if limit < self.rough {
            return;
        }
        // Enumerate small rough cofactors once; for the tail, read their prefix sum at each remaining quotient.
        let small = root / product;
        let split = if small < self.rough {
            0
        } else {
            self.keys.partition_point(|x| x.0 <= small)
        };
        let mut left = split;
        let max_count = usize::try_from(limit / self.rough).unwrap_or(usize::MAX);
        let mut right = self.keys.len().min(max_count);
        while left < right {
            let mid = left + (right - left) / 2;
            if (mid as u64 + 1) * self.keys[mid].0 <= limit {
                left = mid + 1;
            } else {
                right = mid;
            }
        }
        for (k, v) in &self.keys[..split] {
            update::<G, SUB>(
                &mut self.difference[(product * k) as usize - 1 - self.offset],
                &mul(weight, v),
            );
        }
        for (k, v) in &self.keys[split..left] {
            let d = limit / k;
            update::<G, SUB>(
                &mut self.difference[len - d as usize - self.offset],
                &mul(weight, v),
            );
        }
        let cut = if left == self.keys.len() {
            self.max_k as u64
        } else if left == 0 {
            self.rough - 1
        } else {
            self.keys[left - 1].0
        };
        let cut = cut.max(self.rough - 1).max(small);
        let end = (limit / (cut + 1)) as usize;
        if end == 0 {
            return;
        }
        let previous = mul(weight, &input.data[cut as usize - 1]);
        if SUB {
            G::operate_assign(&mut self.difference[len - end - self.offset], &previous);
        } else {
            G::rinv_operate_assign(&mut self.difference[len - end - self.offset], &previous);
        }
        if self.high.len() < end {
            self.high.resize(end, G::unit());
        }
        let big = (((len - input.root) as u64 / product).min(end as u64)) as usize;
        for (d, x) in self.high[..big].iter_mut().enumerate() {
            update::<G, SUB>(
                x,
                &mul(weight, &input.data[len - (d + 1) * product as usize]),
            );
        }
        for d in big + 1..=end {
            update::<G, SUB>(
                &mut self.high[d - 1],
                &mul(weight, &input.data[(limit / d as u64) as usize - 1]),
            );
        }
    }
}

fn update<G, const SUB: bool>(value: &mut G::T, delta: &G::T)
where
    G: AbelianGroup,
{
    if SUB {
        G::rinv_operate_assign(value, delta);
    } else {
        G::operate_assign(value, delta);
    }
}

#[cfg(target_arch = "x86_64")]
mod modular {
    use super::{super::advise_huge_pages, Invertible, ProductSum, Ring};
    use std::{arch::x86_64::*, mem::transmute, ops::Range};

    // On inversion, other contains just the inverse of f(1).
    #[target_feature(enable = "avx2,bmi2")]
    pub fn product<R, const INVERSE: bool>(
        n: u64,
        input: &[R::T],
        other: &[R::T],
    ) -> Option<Vec<R::T>>
    where
        R: Ring<Additive: Invertible>,
    {
        if n >= 1 << 56 {
            return None;
        }
        let mut left = [R::product_sum()];
        let mut right = [R::product_sum()];
        let (modulus, f, _) = ProductSum::modular_view(input, &mut left)?;
        let (_, g, _) = ProductSum::modular_view(other, &mut right)?;
        if !(2..=1 << 31).contains(&modulus) {
            return None;
        }
        let modulus = u64::from(modulus);
        let finish = |v| {
            let mut sum = R::product_sum();
            ProductSum::modular_view(&[], std::slice::from_mut(&mut sum))
                .unwrap()
                .2[0] = v;
            if INVERSE {
                R::mul(&other[0], &R::neg(&sum.finish()))
            } else {
                sum.finish()
            }
        };
        let raw = |x: &R::T| {
            ProductSum::modular_view(std::slice::from_ref(x), &mut [R::product_sum()])
                .unwrap()
                .1[0]
        };
        let root = n.isqrt() as usize;
        let large = (n / (root + 1) as u64) as usize;
        let len = root + large;
        let mut cube = 1usize;
        while (cube + 1).pow(3) <= n as usize {
            cube += 1;
        }
        // Each dot product is at most 2(m-1)² < K = 2^32 m.
        // Adding it to a folded value stays below 2K <= 2^64.
        let multiple = modulus << 32;
        let fold = |x: u64| x.min(x.wrapping_sub(multiple));
        let pack = |x: u32, y: u32| u64::from(x) | (u64::from(y) << 32);
        let diff = |x: u32, y: u32| x.wrapping_sub(y).min(x + modulus as u32 - y);
        // Reversing f and g in the prefix pairs lets one dot product
        // handle the two orders of a pair of distinct factors.
        let mut weights = vec![0; root + 1];
        advise_huge_pages(&mut weights);
        let mut result = Vec::with_capacity(len);
        advise_huge_pages(&mut result);
        // Four extra slots for the quotient pipeline.
        let mut reciprocals = vec![0; root + 5];
        advise_huge_pages(&mut reciprocals);

        const BLOCK: usize = 8192;
        weights[1] = pack(f[0], g[0]);
        if INVERSE {
            result.push(other[0].clone());
            // For lo <= ab < 2*lo and a,b >= 2, both inverse coefficients
            // are known before the block starts. Use the reciprocal space as scratch.
            let mut lo = 2;
            while lo <= root {
                let hi = (root + 1).min(2 * lo).min(lo + BLOCK);
                let sums = &mut reciprocals[..hi - lo];
                sums.fill(0);
                for a in 2..=(hi - 1).isqrt() {
                    let mut b = a.max(lo.div_ceil(a));
                    if a == b {
                        let j = a * a - lo;
                        sums[j] = fold(sums[j] + diagonal(weights[a]));
                        b += 1;
                    }
                    let x = weights[a].rotate_left(32);
                    for (i, &w) in (a * b..hi).step_by(a).zip(&weights[b..]) {
                        sums[i - lo] = fold(sums[i - lo] + dot(x, w));
                    }
                }
                for (i, &v) in (lo..hi).zip(&*sums) {
                    let x = diff(f[i - 1], f[i - 2]);
                    let y = finish(fold(v + u64::from(x) * u64::from(g[0])));
                    weights[i] = pack(x, raw(&y));
                    result.push(R::add(&result[i - 2], &y));
                }
                lo = hi;
            }
        } else {
            for ((x, y), slot) in f[..root]
                .windows(2)
                .zip(g[..root].windows(2))
                .zip(&mut weights[2..])
            {
                *slot = pack(diff(x[1], x[0]), diff(y[1], y[0]));
            }
        }

        let mut partial = vec![0; root + 1];
        advise_huge_pages(&mut partial);
        let mut cells = vec![Cell::default(); len.min(BLOCK)];
        for (b, r) in reciprocals.iter_mut().enumerate().skip(2) {
            *r = u64::MAX / b as u64 + 1;
        }
        let mut rows: Vec<_> = (1..=cube)
            .map(|a| {
                let m = n / a as u64;
                (
                    m,
                    m.isqrt() as usize,
                    if INVERSE { a.max(large / a + 1) } else { a },
                )
            })
            .collect();
        let mut tile = Tile {
            weights: &weights,
            reciprocals: &reciprocals,
            partial: &mut partial,
            cells: &mut cells,
            lower: 0,
            len,
            multiple,
        };
        let mut removed = 0;
        let mut running = 0;
        let mut upper = if INVERSE { root } else { len };
        while upper >= cube {
            let high = upper > root;
            let width = if high {
                BLOCK
            } else {
                (upper / 64).clamp(1024, BLOCK)
            };
            let lower = upper
                .saturating_sub(width - 1)
                .max(if high { root + 1 } else { cube });
            let mut sums = [R::product_sum()];
            let g = if INVERSE {
                ProductSum::modular_view(&result, &mut sums)?.1
            } else {
                g
            };
            tile.lower = lower;
            for ((slot, &x), &y) in tile
                .cells
                .iter_mut()
                .zip(&f[lower - 1..upper])
                .zip(&g[lower - 1..upper])
            {
                *slot = Cell {
                    prefix: pack(y, x),
                    sum: 0,
                };
            }
            // For a <= b <= q = floor(n/ab), process the three possible
            // output divisors together. Above sqrt(n), q has rank len+1-ab.
            let limit = if high {
                (len + 1 - lower) as u64
            } else {
                n / lower as u64
            };
            let start = if high {
                1
            } else {
                (n / (upper as u64 * (upper + 1) as u64)) as usize + 1
            };
            let stop = cube.min(limit.isqrt() as usize);
            for a in start..=stop {
                let (m, last, b) = &mut rows[a - 1];
                let end = (*last).min((limit / a as u64) as usize);
                if end < *b {
                    continue;
                }
                if *b == a {
                    let j = if high {
                        len + 1 - a * a
                    } else {
                        (*m / a as u64) as usize
                    };
                    let cell = &mut tile.cells[j - lower];
                    tile.partial[a] = fold(fold(tile.partial[a]) + dot(weights[a], cell.prefix));
                    cell.sum = fold(cell.sum + diagonal(weights[a]));
                    *b += 1;
                    if *b > end {
                        continue;
                    }
                }
                // SAFETY: b starts after the preceding tile (or the diagonal),
                // and end caps it at both sqrt(m) and the last rank in this tile.
                unsafe {
                    if high {
                        tile.row::<true, false>(a, *b..end + 1, *m);
                    } else {
                        tile.row::<false, false>(a, *b..end + 1, *m);
                    }
                }
                *b = end + 1;
            }
            if high {
                result.extend(tile.cells[..=upper - lower].iter().rev().map(|cell| {
                    running = fold(running + cell.sum);
                    finish(running)
                }));
            } else {
                // At d > cbrt(n), partial[d] covers the strips a <= n/d². At
                // d = floor(sqrt(n/a)), remove the full row a from the suffix
                // and the diagonal overlap of the two strips from partial[a].
                while removed < cube && rows[removed].1 >= lower {
                    let cell = &mut tile.cells[rows[removed].1 - lower];
                    let sub = 2 * modulus * modulus - dot(weights[removed + 1], cell.prefix);
                    cell.sum = fold(cell.sum + sub);
                    let v = &mut tile.partial[removed + 1];
                    *v = fold(fold(*v) + modulus * modulus - diagonal(cell.prefix));
                    removed += 1;
                }
                let skip = usize::from(lower == cube);
                let range = lower + skip..upper + 1;
                let changes = tile.cells[skip..upper - lower + 1].iter().rev();
                let mut value = |cell: &Cell, v: u64| {
                    running = fold(running + cell.sum);
                    fold(running + fold(v))
                };
                if INVERSE {
                    for (x, cell) in tile.partial[range].iter_mut().rev().zip(changes) {
                        *x = value(cell, *x);
                    }
                } else {
                    result.extend(
                        tile.partial[range]
                            .iter()
                            .rev()
                            .zip(changes)
                            .map(|(&x, cell)| finish(value(cell, x))),
                    );
                }
            }
            upper = lower - 1;
        }
        if !INVERSE {
            result.extend(tile.partial[1..=cube].iter().rev().copied().map(finish));
            return Some(result);
        }
        // The dense inverse already contributes 1 to the suffix sums above.
        // For d <= cbrt(n) the hyperbola formula starts from scratch instead.
        for v in &mut tile.partial[1..=cube] {
            *v = fold(*v + modulus * modulus - diagonal(weights[1]));
        }
        // The prefix solved at index ab contributes to the sums at a and b.
        // Proper divisors of the indices in a block lie below it, so these
        // updates can wait until the whole block is solved.
        upper = large;
        while upper > 0 {
            let lower = upper.saturating_sub(BLOCK - 1).max(upper / 2 + 1);
            tile.lower = lower;
            for d in (lower..=upper).rev() {
                let v = fold(tile.partial[d] + (weights[1] >> 32) * u64::from(f[len - d]));
                let x = finish(v);
                tile.cells[d - lower].prefix = pack(raw(&x), f[len - d]);
                result.push(x);
            }
            for (a, &w) in weights.iter().enumerate().take(upper.isqrt() + 1).skip(1) {
                let mut b = a.max(lower.div_ceil(a)).max(2);
                if a == b {
                    tile.partial[a] =
                        fold(tile.partial[a] + dot(w, tile.cells[a * a - lower].prefix));
                    b += 1;
                }
                let end = upper / a;
                if b <= end {
                    // SAFETY: a < b and lower <= ab <= upper <= large.
                    unsafe {
                        tile.row::<false, true>(a, b..end + 1, 0);
                    }
                }
            }
            upper = lower - 1;
        }
        Some(result)
    }

    #[derive(Clone, Copy, Default)]
    #[repr(C, align(16))]
    struct Cell {
        prefix: u64,
        sum: u64,
    }

    struct Tile<'a> {
        weights: &'a [u64],
        reciprocals: &'a [u64],
        partial: &'a mut [u64],
        cells: &'a mut [Cell],
        lower: usize,
        len: usize,
        multiple: u64,
    }

    #[inline]
    fn dot(x: u64, y: u64) -> u64 {
        u64::from(x as u32) * u64::from(y as u32) + (x >> 32) * (y >> 32)
    }

    #[inline]
    fn diagonal(x: u64) -> u64 {
        u64::from(x as u32) * (x >> 32)
    }

    impl Tile<'_> {
        // Requires a < b <= root throughout the range. The indices ab (propagation)
        // or the ranks of floor(m/b), b <= sqrt(m), must lie in this tile.
        #[inline]
        #[target_feature(enable = "avx2,bmi2")]
        unsafe fn row<const HIGH: bool, const PROPAGATE: bool>(
            &mut self,
            a: usize,
            range: Range<usize>,
            m: u64,
        ) {
            let mut b = range.start;
            let end = range.end;
            let x = self.weights[a];
            let y = x.rotate_left(32);
            let multiple = self.multiple;
            let fold = |v: u64| v.min(v.wrapping_sub(multiple));
            let xx = _mm256_set1_epi64x(x as i64);
            let yy = _mm256_set1_epi64x(y as i64);
            let kk = _mm256_set1_epi64x(self.multiple as i64);
            let reduce = |v| _mm256_min_epu32(v, _mm256_sub_epi32(v, kk));
            let mul = |v, u| {
                _mm256_add_epi64(
                    _mm256_mul_epu32(v, u),
                    _mm256_mul_epu32(_mm256_srli_epi64::<32>(v), _mm256_srli_epi64::<32>(u)),
                )
            };
            let mut sum = _mm256_setzero_si256();
            // The high half of m*ceil(2^64/i) gives floor(m/i) if m*i < 2^64.
            let fast = m.checked_mul((end - 1) as u64).is_some();
            if !HIGH && !PROPAGATE && fast && b + 8 <= end {
                let stop = b + (end - b) / 8 * 8;
                // SAFETY: the row bounds give distinct indices in this tile,
                // and the reciprocals give exact quotients.
                sum = unsafe {
                    // For modulus <= 2^30, four products fit below K. Each b
                    // sees consecutive rows a, so an odd row can leave partial[b]
                    // below K + 2(m-1)²; the next row or reader folds it first.
                    if multiple <= 1 << 62 && a % 2 == 1 {
                        self.accumulate::<false>(b..stop, m, xx, yy)
                    } else {
                        self.accumulate::<true>(b..stop, m, xx, yy)
                    }
                };
                b = stop;
            }
            let index = |i: usize| {
                if PROPAGATE {
                    a * i
                } else if HIGH {
                    self.len + 1 - a * i
                } else if fast {
                    super::quotient(m, self.reciprocals[i])
                } else {
                    (m / i as u64) as usize
                }
            };
            while b + 4 <= end {
                let ids = [b, b + 1, b + 2, b + 3].map(|i| index(i) - self.lower);
                let [i, j, l, r] = ids;
                let z = self.cells.as_mut_ptr();
                // SAFETY: the four cells lie in this tile and are 16-byte aligned.
                let read = |i: usize| unsafe { _mm_load_si128(z.add(i).cast()) };
                let even = _mm256_inserti128_si256::<1>(_mm256_castsi128_si256(read(i)), read(l));
                let odd = _mm256_inserti128_si256::<1>(_mm256_castsi128_si256(read(j)), read(r));
                let p = _mm256_unpacklo_epi64(even, odd);
                // SAFETY: b..b+4 is within both weights and partial.
                let ptr = self.partial.as_mut_ptr().wrapping_add(b).cast();
                let v = unsafe { _mm256_loadu_si256(self.weights.as_ptr().add(b).cast()) };
                sum = reduce(_mm256_add_epi64(sum, mul(v, p)));
                if !PROPAGATE || a > 1 {
                    let d = unsafe { _mm256_loadu_si256(ptr) };
                    let value = reduce(_mm256_add_epi64(d, mul(xx, p)));
                    // SAFETY: write back to the same entries.
                    unsafe { _mm256_storeu_si256(ptr, value) };
                }
                if !PROPAGATE {
                    let old = _mm256_unpackhi_epi64(even, odd);
                    let tail = reduce(_mm256_add_epi64(old, mul(v, yy)));
                    // SAFETY: write back to the same entries. Each lane is a u64.
                    let values: [u64; 4] = unsafe { transmute(tail) };
                    for (idx, v) in ids.into_iter().zip(values) {
                        unsafe { (*z.add(idx)).sum = v };
                    }
                }
                b += 4;
            }
            // SAFETY: one u64 per lane.
            let [s, t, u, v]: [u64; 4] = unsafe { transmute(sum) };
            let mut total = fold(fold(s + t) + fold(u + v));
            for i in b..end {
                let cell = &mut self.cells[index(i) - self.lower];
                total = fold(total + dot(self.weights[i], cell.prefix));
                if !PROPAGATE || a > 1 {
                    self.partial[i] = fold(self.partial[i] + dot(x, cell.prefix));
                }
                if !PROPAGATE {
                    cell.sum = fold(cell.sum + dot(y, self.weights[i]));
                }
            }
            self.partial[a] = fold(fold(self.partial[a]) + total);
        }

        // A nonempty multiple of 8 entries, with four more reciprocals for
        // lookahead. Quotients must be exact, below 2^28 and address distinct
        // cells of this tile.
        #[inline]
        #[target_feature(enable = "avx2,bmi2")]
        unsafe fn accumulate<const REDUCE: bool>(
            &mut self,
            range: Range<usize>,
            m: u64,
            xx: __m256i,
            yy: __m256i,
        ) -> __m256i {
            // Compute the next four quotient offsets while using the current
            // four. Each lane adds two products per step.
            macro_rules! step {
                ($offset:literal, $cur:literal, $next:literal, $flush:literal) => {
                    concat! {
                        "vmovdqu ymm0, [{wd}+", $offset, "]\n",
                        "vmovdqa xmm1, [{base}+{", $cur, "0}]\n",
                        "mulx {", $next, "0}, {", $next, "0}, [{ip}+", $offset, "+32]\n",
                        "vmovdqa xmm2, [{base}+{", $cur, "1}]\n",
                        "vpsrlq ymm3, ymm0, 32\n",
                        "vinserti128 ymm1, ymm1, [{base}+{", $cur, "2}], 1\n",
                        "vpmuludq ymm4, ymm0, {hi}\n",
                        "mulx {", $next, "1}, {", $next, "1}, [{ip}+", $offset, "+40]\n",
                        "vinserti128 ymm2, ymm2, [{base}+{", $cur, "3}], 1\n",
                        "vpmuludq ymm5, ymm3, {lo}\n",
                        "vpunpcklqdq ymm6, ymm1, ymm2\n",
                        "vpunpckhqdq ymm7, ymm1, ymm2\n",
                        "mulx {", $next, "2}, {", $next, "2}, [{ip}+", $offset, "+48]\n",
                        "vpsrlq ymm8, ymm6, 32\n",
                        "vpmuludq ymm9, ymm6, {lo}\n",
                        "vpaddq ymm4, ymm4, ymm5\n",
                        "vpmuludq ymm0, ymm0, ymm6\n",
                        "mulx {", $next, "3}, {", $next, "3}, [{ip}+", $offset, "+56]\n",
                        "vpaddq ymm4, ymm4, ymm7\n",
                        "vpmuludq ymm5, ymm8, {hi}\n",
                        "vpaddq ymm9, ymm9, [{md}+", $offset, "]\n",
                        "shl {", $next, "0:e}, 4\n",
                        "vpmuludq ymm3, ymm3, ymm8\n",
                        "vpaddd ymm7, ymm4, {neg}\n",
                        "vpminud ymm4, ymm7, ymm4\n",
                        "shl {", $next, "1:e}, 4\n",
                        "vpaddq ymm9, ymm9, ymm5\n",
                        "vpunpcklqdq ymm1, ymm1, ymm4\n",
                        "vpblendd ymm2, ymm2, ymm4, 204\n",
                        "vpaddq ymm3, ymm0, ymm3\n",
                        "shl {", $next, "2:e}, 4\n",
                        "vmovdqa [{base}+{", $cur, "0}], xmm1\n",
                        ".if {reduce}\n",
                        "vpaddd ymm5, ymm9, {neg}\n",
                        "vpminud ymm9, ymm9, ymm5\n",
                        ".endif\n",
                        "vmovdqa [{base}+{", $cur, "1}], xmm2\n",
                        "shl {", $next, "3:e}, 4\n",
                        "vextracti128 [{base}+{", $cur, "2}], ymm1, 1\n",
                        "vpaddq {sum}, {sum}, ymm3\n",
                        ".if {reduce} + ", $flush, "\n",
                        "vpaddd ymm10, {sum}, {neg}\n",
                        "vpminud {sum}, ymm10, {sum}\n",
                        ".endif\n",
                        "vextracti128 [{base}+{", $cur, "3}], ymm2, 1\n",
                        "vmovdqu [{md}+", $offset, "], ymm9\n",
                    }
                };
            }
            let mut sum = _mm256_setzero_si256();
            // SAFETY: each Cell is 16-byte aligned and indexed by a quotient
            // below 2^28, so its byte offset fits in 32 bits.
            unsafe {
                let ptr = self.reciprocals.as_ptr().add(range.start);
                let base = self.cells.as_mut_ptr().wrapping_sub(self.lower);
                std::arch::asm!(
                    "mulx {i0}, {i0}, [{ip}]",
                    "mulx {i1}, {i1}, [{ip}+8]",
                    "mulx {i2}, {i2}, [{ip}+16]",
                    "mulx {i3}, {i3}, [{ip}+24]",
                    "shl {i0:e}, 4",
                    "shl {i1:e}, 4",
                    "shl {i2:e}, 4",
                    "shl {i3:e}, 4",
                    ".p2align 5",
                    "2:",
                    step!(0, "i", "j", 0),
                    step!(32, "j", "i", 1),
                    "add {md}, 64",
                    "add {wd}, 64",
                    "add {ip}, 64",
                    "cmp {ip},{stop}",
                    "jb 2b",
                    ip = inout(reg) ptr => _,
                    stop = in(reg) self.reciprocals.as_ptr().add(range.end),
                    base = in(reg) base,
                    wd = inout(reg) self.weights.as_ptr().add(range.start) => _,
                    md = inout(reg) self.partial.as_mut_ptr().add(range.start) => _,
                    in("rdx") m,
                    i0 = out(reg) _, i1 = out(reg) _, i2 = out(reg) _, i3 = out(reg) _,
                    j0 = out(reg) _, j1 = out(reg) _, j2 = out(reg) _, j3 = out(reg) _,
                    lo = in(ymm_reg) xx,
                    hi = in(ymm_reg) yy,
                    reduce = const REDUCE as u8,
                    neg = in(ymm_reg) _mm256_set1_epi64x(self.multiple.wrapping_neg() as i64),
                    sum = inout(ymm_reg) sum,
                    out("ymm0") _, out("ymm1") _, out("ymm2") _, out("ymm3") _, out("ymm4") _,
                    out("ymm5") _, out("ymm6") _, out("ymm7") _, out("ymm8") _, out("ymm9") _, out("ymm10") _,
                    options(nostack)
                );
            }
            sum
        }
    }
}

enum DirichletOperand<'a, T> {
    Factor(&'a DirichletPrefixSums<T>),
    Inverse(T),
}

fn quotient_reciprocals(x: u64, first: usize, end: usize, reciprocals: &[u64]) -> &[u64] {
    // ceil(2^64/i) gives the exact quotient when x*i < 2^64.
    if first <= end && x <= u64::MAX / end as u64 {
        &reciprocals[first - 2..end - 1]
    } else {
        &[]
    }
}

#[inline]
fn quotient(x: u64, reciprocal: u64) -> usize {
    ((u128::from(x) * u128::from(reciprocal)) >> 64) as usize
}

impl<T> Index<u64> for DirichletPrefixSums<T> {
    type Output = T;
    fn index(&self, value: u64) -> &T {
        &self.data[self.quotient_index(value)]
    }
}

impl<T> IndexMut<u64> for DirichletPrefixSums<T> {
    fn index_mut(&mut self, value: u64) -> &mut T {
        let i = self.quotient_index(value);
        &mut self.data[i]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{
            AddMulOperation, AdditiveOperation, ArrayOperation, Associative, Magma,
            MultiplicativeOperation, SemiRing, Unital,
        },
        math::{PrimeTable, divisor_count_sum},
        num::{
            MInt, One,
            montgomery::{MInt469762049 as M, MontgomeryReduction32},
        },
        tools::{Xorshift, testutil::sample_usize},
    };

    fn inputs(max: usize, samples: usize) -> Vec<usize> {
        let mut cases = sample_usize(&mut Xorshift::default(), 512, 1..=max, samples);
        for k in [2usize, 3, 5, 7, 11, 17, 31, 32, 127, 128, 129] {
            for boundary in [k * k, k * (k + 1), k.pow(3), k.pow(4)] {
                cases.extend((boundary - 1..=boundary + 1).filter(|&n| n <= max));
            }
        }
        cases.sort_unstable();
        cases.dedup();
        cases
    }

    enum Modulo<const P: u32> {}
    impl<const P: u32> MontgomeryReduction32 for Modulo<P> {
        const MOD: u32 = P;
    }

    // The default product sum keeps the reference on the generic path.
    impl<const P: u32> SemiRing for Modulo<P> {
        type T = MInt<Self>;
        type Additive = AdditiveOperation<Self::T>;
        type Multiplicative = MultiplicativeOperation<Self::T>;
    }

    fn modular_tables<const P: u32, const N: usize>(
        mut check: impl FnMut([DirichletPrefixSums<MInt<Modulo<P>>>; N]),
    ) {
        let mut rng = Xorshift::default();
        // A second tile first appears above sqrt(n) at 8193 * 8194 (8193 > 8192
        // quotients), and in [cbrt(n), sqrt(n)] at 1132² (1132 - 108 + 1 > 1024).
        for boundary in [8193 * 8194, 1132u64.pow(2)] {
            for n in boundary - 1..=boundary {
                for low in [0, P - 32] {
                    check(std::array::from_fn(|_| {
                        DirichletPrefixSums::from_fn(n, |q| {
                            MInt::new_unchecked(rng.random(low.max(u32::from(q == 1))..P))
                        })
                    }));
                }
                // Raw coefficients P - 1 give the largest products, and a zero
                // coefficient at every multiple of 4 the largest row corrections.
                check(std::array::from_fn(|_| {
                    DirichletPrefixSums::from_fn(n, |q| MInt::new_unchecked(P - (q - q / 4) as u32))
                }));
            }
        }
    }

    #[test]
    fn quotient_indices() {
        for n in 1..=1024 {
            let mut quotients: Vec<_> = (1..=n).rev().map(|i| n / i).collect();
            quotients.dedup();
            let array = DirichletPrefixSums::from_fn(n, |q| q);
            assert_eq!(array.as_slice(), quotients);
            let mut indices = DirichletPrefixSums::zeros(n);
            for (i, &q) in quotients.iter().enumerate() {
                assert_eq!(array.quotient_index(q), i);
                indices[q] = i;
            }
            assert!(indices.as_slice().iter().copied().eq(0..quotients.len()));
        }
    }

    #[test]
    fn prime_sums() {
        const MAX: usize = 4_000_000;
        let table = PrimeTable::new(MAX as u32);
        let mut expected = vec![[0i64; 2]; MAX + 1];
        for k in 1..=MAX {
            expected[k] = expected[k - 1];
            if table.is_prime(k as u32) {
                expected[k][0] += 1;
                expected[k][1] += [0, 1, -1][k % 3];
            }
        }
        let mul = |a: &[i64; 2], b: &[i64; 2]| [a[0] * b[0], a[1] * b[1]];
        for n in inputs(MAX, 600) {
            let sums =
                DirichletPrefixSums::from_fn(n as u64, |q| [q as i64, i64::from(q % 3 == 1)])
                    .prime_prefix_sums::<ArrayOperation<AdditiveOperation<_>, 2>>(mul);
            let expected = DirichletPrefixSums::from_fn(n as u64, |q| expected[q as usize]);
            assert_eq!(sums.as_slice(), expected.as_slice(), "n = {n}");
        }
    }

    #[test]
    fn divisor_sums() {
        const MAX: usize = 2_000_000;
        let mut sigma = vec![0u64; MAX + 1];
        for d in 1..=MAX {
            for k in (d..=MAX).step_by(d) {
                sigma[k] += d as u64;
            }
        }
        let table = PrimeTable::new(MAX as u32);
        let mut primes = vec![0u64; MAX + 1];
        for k in 1..=MAX {
            sigma[k] += sigma[k - 1];
            primes[k] = primes[k - 1];
            if table.is_prime(k as u32) {
                primes[k] += k as u64 + 1;
            }
        }
        let prime_power = |p, e| M::from((0..e).fold(1u64, |sum, _| sum * p + 1));
        for n in inputs(MAX, 500) {
            let sums = DirichletPrefixSums::from_fn(n as u64, |q| M::from(primes[q as usize]));
            let all = sums
                .clone()
                .multiplicative_prefix_sums::<AddMulOperation<_>>(prime_power);
            let expected = DirichletPrefixSums::from_fn(n as u64, |q| M::from(sigma[q as usize]));
            assert_eq!(all.as_slice(), expected.as_slice(), "n = {n}");
            let top = sums.multiplicative_sum::<AddMulOperation<_>>(prime_power);
            assert_eq!(top, expected[n as u64], "n = {n}");
        }
    }

    #[test]
    fn square_indicator() {
        let prime_power = |_, e: u32| i64::from(e.is_multiple_of(2));
        let boundary = 257u64.pow(4);
        let cases = inputs(8usize.pow(8) + 1, 120)
            .into_iter()
            .map(|n| n as u64)
            .chain(boundary - 1..=boundary + 1);
        for n in cases {
            let sums = DirichletPrefixSums::<i64>::zeros(n);
            let all = sums
                .clone()
                .multiplicative_prefix_sums::<AddMulOperation<_>>(prime_power);
            let expected = DirichletPrefixSums::from_fn(n, |q| q.isqrt() as i64);
            assert_eq!(all.as_slice(), expected.as_slice(), "n = {n}");
            let top = sums.multiplicative_sum::<AddMulOperation<_>>(prime_power);
            assert_eq!(top, expected[n], "n = {n}");
        }
    }

    crate::define_monoid!(
        Triangular,
        [M; 3],
        |a, b| [a[0] * b[0], a[0] * b[1] + a[1] * b[2], a[2] * b[2]],
        [M::one(), M::zero(), M::one()]
    );
    impl SemiRing for Triangular {
        type T = [M; 3];
        type Additive = ArrayOperation<AdditiveOperation<M>, 3>;
        type Multiplicative = Self;
    }

    fn prefix_sums<R>(values: &mut [R::T])
    where
        R: SemiRing,
    {
        let mut sum = R::zero();
        for value in values {
            R::add_assign(&mut sum, value);
            *value = sum.clone();
        }
    }

    #[test]
    fn dirichlet_convolve() {
        fn check<R>(mut coefficient: impl FnMut() -> R::T)
        where
            R: Ring<Additive: Invertible>,
            R::T: std::fmt::Debug + PartialEq,
        {
            const MAX: usize = 131072;
            let mut f: Vec<_> = (0..=MAX).map(|_| coefficient()).collect();
            let mut g: Vec<_> = (0..=MAX).map(|_| coefficient()).collect();
            let mut h = vec![R::zero(); MAX + 1];
            for i in 1..=MAX {
                for j in 1..=MAX / i {
                    R::add_assign(&mut h[i * j], &R::mul(&f[i], &g[j]));
                }
            }
            for values in [&mut f, &mut g, &mut h] {
                prefix_sums::<R>(&mut values[1..]);
            }
            for n in inputs(MAX, 750) {
                let table =
                    |v: &[R::T]| DirichletPrefixSums::from_fn(n as u64, |q| v[q as usize].clone());
                let actual = table(&f).dirichlet_convolve::<R>(&table(&g));
                assert_eq!(actual.as_slice(), table(&h).as_slice(), "n = {n}");
            }
        }
        let mut rng = Xorshift::default();
        check::<AddMulOperation<i64>>(|| rng.random(-40..=40));
        check::<Triangular>(|| std::array::from_fn(|_| M::from(rng.random(..1000u32))));
        check::<AddMulOperation<MInt<Modulo<{ (1 << 31) - 1 }>>>>(|| {
            MInt::new_unchecked((1 << 31) - 1 - rng.random(1..=32u32))
        });
        let n = 20_000u64.pow(2);
        let ones = DirichletPrefixSums::from_fn(n, M::from);
        let divisors = ones.dirichlet_convolve::<AddMulOperation<_>>(&ones);
        for q in DirichletPrefixSums::<M>::quotients(n) {
            assert_eq!(divisors[q], M::from(divisor_count_sum(q) as u64));
        }
    }

    #[test]
    fn dirichlet_inverse() {
        fn check<R>(first: R::T, inv: R::T, mut coefficient: impl FnMut() -> R::T)
        where
            R: Ring<Additive: Invertible>,
            R::T: std::fmt::Debug + PartialEq,
        {
            const MAX: usize = 131072;
            let mut f: Vec<_> = (0..=MAX).map(|_| coefficient()).collect();
            f[1] = first;
            let mut g = vec![R::zero(); MAX + 1];
            g[1] = R::one();
            for i in 1..=MAX {
                let value = R::mul(&g[i], &inv);
                g[i] = value.clone();
                for j in 2..=MAX / i {
                    R::sub_assign(&mut g[i * j], &R::mul(&value, &f[j]));
                }
            }
            for values in [&mut f, &mut g] {
                prefix_sums::<R>(&mut values[1..]);
            }
            for n in inputs(MAX, 750) {
                let table =
                    |v: &[R::T]| DirichletPrefixSums::from_fn(n as u64, |q| v[q as usize].clone());
                let actual = table(&f).dirichlet_inverse::<R>(inv.clone());
                assert_eq!(actual.as_slice(), table(&g).as_slice(), "n = {n}");
            }
        }
        let mut rng = Xorshift::default();
        let a = M::from(3u32);
        check::<AddMulOperation<M>>(a, a.inv(), || M::from(rng.random(..1000u32)));
        check::<Triangular>([a, a, M::one()], [a.inv(), -M::one(), M::one()], || {
            std::array::from_fn(|_| M::from(rng.random(..1000u32)))
        });
    }

    #[test]
    fn reciprocal_boundary() {
        let reciprocals: Vec<_> = (2..=512).map(|d| u64::MAX / d + 1).collect();
        for end in 2..=512 {
            let limit = u64::MAX / end as u64;
            for x in [limit - 1, limit, limit + 1, u64::MAX - 1, u64::MAX] {
                let fast = quotient_reciprocals(x, 2, end, &reciprocals);
                let indices = fast
                    .iter()
                    .map(|&r| quotient(x, r))
                    .chain((2 + fast.len()..=end).map(|i| (x / i as u64) as usize));
                assert!(indices.eq((2..=end).map(|i| (x / i as u64) as usize)));
            }
        }
    }

    #[test]
    fn mertens() {
        let mut sum = 0i128;
        let table: Vec<_> = PrimeTable::new(1_000_000)
            .moebius_table()
            .into_iter()
            .map(|mu| {
                sum += i128::from(mu);
                sum
            })
            .collect();
        for n in inputs(1_000_000, 512) {
            let values = DirichletPrefixSums::mertens(n as u64);
            for q in DirichletPrefixSums::<i128>::quotients(n as u64) {
                assert_eq!(values[q], table[q as usize]);
            }
        }
    }

    #[test]
    fn modular_convolve() {
        fn check<const P: u32>() {
            modular_tables(|[f, g]| {
                let actual = f.dirichlet_convolve::<AddMulOperation<_>>(&g);
                let expected = f.dirichlet_convolve::<Modulo<P>>(&g);
                assert_eq!(actual.as_slice(), expected.as_slice(), "n = {}", f.n);
            });
        }
        check::<{ (1 << 30) - 35 }>();
        check::<{ (1 << 31) - 1 }>();
    }

    #[test]
    fn modular_inverse() {
        fn check<const P: u32>() {
            modular_tables(|[f]| {
                let inv = f[1].inv();
                let actual = f.dirichlet_inverse::<AddMulOperation<_>>(inv);
                let expected = f.dirichlet_inverse::<Modulo<P>>(inv);
                assert_eq!(actual.as_slice(), expected.as_slice(), "n = {}", f.n);
            });
        }
        check::<{ (1 << 30) - 35 }>();
        check::<{ (1 << 31) - 1 }>();
    }
}
