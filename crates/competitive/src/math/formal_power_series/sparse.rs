#[cfg(target_arch = "x86_64")]
use super::super::{SimdBackend, montgomery_simd, simd_backend};
use super::{FormalPowerSeriesCoefficient, MIntConvert, gcd};

pub enum SparseOperation<T> {
    Inv,
    Log,
    Exp,
    Pow(T),
}

impl<T> SparseOperation<T>
where
    T: FormalPowerSeriesCoefficient,
{
    pub fn coefficients(
        &self,
        data: &[T],
        deg: usize,
        factor: usize,
        initial: impl FnOnce() -> T,
    ) -> Option<Vec<T>> {
        let limit = deg.next_power_of_two().trailing_zeros() as usize * factor;
        let data = &data[..deg.min(data.len())];
        let has_constant = data.first().is_some_and(|a| !a.is_zero());
        let limit = limit.checked_sub(usize::from(has_constant))?;
        let mut degrees = Vec::new();
        let mut step = 0;
        for (i, a) in data.iter().enumerate().skip(1) {
            if !a.is_zero() {
                degrees.push(i);
                if degrees.len() > limit {
                    return None;
                }
                if step != 1 {
                    step = gcd(step, i as u64);
                }
            }
        }
        let initial = initial();
        if step == 0 {
            let mut f = vec![T::zero(); deg];
            f[0] = initial;
            return Some(f);
        }
        let step = step as usize;
        let len = deg.div_ceil(step);
        let terms = |scale: T| {
            degrees
                .iter()
                .copied()
                .map(move |d| (d / step, data[d].clone() * &scale))
        };
        let normalize = || T::one() / data[0].clone();
        let negative = |_: usize, a: T| (-a, T::zero());
        let f = match self {
            Self::Inv => Recurrence::<_, false, false, false>::new(terms(normalize()), negative)
                .solve(len, initial),
            Self::Log => Recurrence::<_, false, true, false>::new(terms(normalize()), negative)
                .solve(len, initial),
            Self::Exp => Recurrence::<_, true, false, false>::new(terms(T::one()), |d, a| {
                (T::from(d) * a, T::zero())
            })
            .solve(len, initial),
            Self::Pow(power) => {
                let factor = power.clone() + T::one();
                Recurrence::<_, true, false, true>::new(terms(normalize()), |d, a| {
                    (T::from(d) * &factor * &a, -a)
                })
                .solve(len, initial)
            }
        };
        if step == 1 {
            return Some(f);
        }
        let mut expanded = vec![T::zero(); deg];
        for (dst, value) in expanded.iter_mut().step_by(step).zip(f) {
            *dst = value;
        }
        Some(expanded)
    }
}

struct Recurrence<T, const DIVIDE: bool, const INTEGRATE: bool, const LINEAR: bool> {
    taps: Vec<(usize, T, T)>,
}

impl<T, const DIVIDE: bool, const INTEGRATE: bool, const LINEAR: bool>
    Recurrence<T, DIVIDE, INTEGRATE, LINEAR>
where
    T: FormalPowerSeriesCoefficient,
{
    fn new(terms: impl Iterator<Item = (usize, T)>, weights: impl Fn(usize, T) -> (T, T)) -> Self {
        let taps = terms
            .map(|(d, a)| {
                let (constant, slope) = weights(d, a);
                (d, constant, slope)
            })
            .collect();
        Self { taps }
    }

    fn solve(mut self, len: usize, initial: T) -> Vec<T> {
        let min_degree = self.taps[0].0;
        #[cfg(target_arch = "x86_64")]
        {
            let modulus = <T::Base as MIntConvert<usize>>::mod_into();
            let taps = &self.taps;
            if len >= 512
                && taps.len() <= 16
                && (min_degree < 64
                    || min_degree
                        <= len / min_degree
                            * taps.partition_point(|t| t.0 <= min_degree.saturating_mul(2)))
                && modulus < 1 << 30
                && modulus % 2 == 1
                && len <= modulus
                && is_x86_feature_detected!("avx2")
            {
                return self.packed_recurrence(len, &initial);
            }
        }
        let mut f = vec![T::zero(); len];
        f[0] = initial;
        if INTEGRATE {
            for (d, seed) in self.forcing() {
                f[d] = seed;
            }
        }
        if LINEAR {
            for (d, constant, slope) in &mut self.taps {
                *constant += T::from(*d) * &*slope;
            }
        }
        if min_degree >= 64 {
            self.propagate(&mut f);
        } else {
            self.recurrence(&mut f);
        }
        f
    }

    fn forcing(&self) -> impl Iterator<Item = (usize, T)> {
        self.taps
            .iter()
            .map(|(d, constant, _)| (*d, -T::from(*d) * constant))
    }

    fn propagate(&self, f: &mut [T]) {
        // Each update lands after this block, so all its nonzero numerators are final.
        let block = self.taps[0].0.min(1024);
        let mut active = Vec::new();
        let mut prefix = Vec::new();
        for start in (0..f.len()).step_by(block) {
            let end = (start + block).min(f.len());
            active.clear();
            active.extend((start..end).filter(|&i| !f[i].is_zero()));
            if active.is_empty() {
                continue;
            }
            prefix.clear();
            if DIVIDE || INTEGRATE {
                let mut prod = T::one();
                for &i in &active {
                    prefix.push(prod.clone());
                    prod *= T::from(i.max(1));
                }
                let mut inverse = T::one() / prod;
                for (&i, p) in active.iter().zip(&mut prefix).rev() {
                    *p *= &inverse;
                    inverse *= T::from(i.max(1));
                }
            }
            for (j, &i) in active.iter().enumerate() {
                let mut value = f[i].clone();
                if DIVIDE || INTEGRATE {
                    f[i] *= &prefix[j];
                    if DIVIDE {
                        value = f[i].clone();
                    }
                }
                let derivative = T::from(i) * &value;
                for (d, weight, slope) in &self.taps {
                    if *d >= f.len() - i {
                        break;
                    }
                    let mut update = weight.clone() * &value;
                    if LINEAR {
                        update += derivative.clone() * slope;
                    }
                    f[i + *d] += update;
                }
            }
        }
    }

    fn recurrence(&mut self, f: &mut [T]) {
        let taps = &mut self.taps;
        let min_degree = taps[0].0;
        let inverses = if DIVIDE || INTEGRATE {
            Self::reciprocals(f.len())
        } else {
            Vec::new()
        };
        const BLOCK: usize = 16;
        let cut = taps.partition_point(|&(d, _, _)| d < BLOCK);
        let (near, far) = taps.split_at_mut(cut);
        for start in (0..f.len()).step_by(BLOCK) {
            let end = (start + BLOCK).min(f.len());
            let (history, block) = f[..end].split_at_mut(start);
            for (d, weight, slope) in &mut *far {
                if *d >= end {
                    break;
                }
                let i = start.max(*d);
                let src = &history[i - *d..end - *d];
                let dst = &mut block[i - start..];
                for (y, x) in dst.iter_mut().zip(src) {
                    *y += weight.clone() * x;
                    if LINEAR {
                        *weight += &*slope;
                    }
                }
            }
            for i in start.max(min_degree)..end {
                let mut value = f[i].clone();
                for (d, weight, slope) in &mut *near {
                    if *d > i {
                        break;
                    }
                    value += weight.clone() * &f[i - *d];
                    if LINEAR {
                        *weight += &*slope;
                    }
                }
                if DIVIDE {
                    value *= &inverses[i];
                }
                f[i] = value;
            }
        }
        if INTEGRATE {
            for (x, inv) in f.iter_mut().zip(inverses) {
                *x *= inv;
            }
        }
    }

    fn reciprocals(len: usize) -> Vec<T> {
        let mut inv = vec![T::one(); len];
        inv[0] = T::zero();
        let modulus = <T::Base as MIntConvert<usize>>::mod_into();
        let mut i = 2;
        while i < len {
            let q = modulus / i;
            let end = modulus
                .checked_div(q)
                .map_or(len, |last| last.saturating_add(1).min(len));
            let factor = -T::from(q);
            let mut r = modulus % i;
            while i < end {
                inv[i] = inv[r].clone() * &factor;
                r = r.wrapping_sub(q);
                i += 1;
            }
        }
        inv
    }
}

#[cfg(target_arch = "x86_64")]
mod simd;
