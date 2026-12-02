#[cfg(target_arch = "x86_64")]
use super::super::{SimdBackend, montgomery_simd, simd_backend};
#[cfg(target_arch = "x86_64")]
use super::MIntConvert;
use super::{FormalPowerSeriesCoefficient, gcd};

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
        initial: impl FnOnce() -> T,
    ) -> Option<Vec<T>> {
        let data = &data[..deg.min(data.len())];
        // Sixteen products of residues below 2^30 fit in one u64 accumulator.
        let mut degrees = Vec::new();
        let mut step = 0;
        for (i, a) in data.iter().enumerate().skip(1) {
            if !a.is_zero() {
                degrees.push(i);
                if degrees.len() > 16 {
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
        #[cfg(target_arch = "x86_64")]
        {
            let modulus = <T::Base as MIntConvert<usize>>::mod_into();
            if len >= 128
                && modulus < 1 << 30
                && modulus % 2 == 1
                && len <= modulus
                && is_x86_feature_detected!("avx2")
            {
                return unsafe { self.packed_recurrence(len, &initial) };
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
        for i in 0..len {
            let (known, remaining) = f.split_at_mut(i + 1);
            let value = &mut known[i];
            if value.is_zero() {
                continue;
            }
            if DIVIDE && i != 0 {
                *value /= T::from(i);
            }
            let derivative = LINEAR.then(|| T::from(i) * &*value);
            for (lag, weight, slope) in &self.taps {
                if *lag > remaining.len() {
                    break;
                }
                let mut delta = weight.clone() * &*value;
                if let Some(d) = &derivative {
                    delta += d.clone() * slope;
                }
                remaining[*lag - 1] += delta;
            }
            if INTEGRATE && i != 0 {
                *value /= T::from(i);
            }
        }
        f
    }

    fn forcing(&self) -> impl Iterator<Item = (usize, T)> {
        self.taps
            .iter()
            .map(|(d, constant, _)| (*d, -T::from(*d) * constant))
    }
}

#[cfg(target_arch = "x86_64")]
mod simd;
