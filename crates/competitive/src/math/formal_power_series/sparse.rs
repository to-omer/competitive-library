#[cfg(target_arch = "x86_64")]
use super::super::{SimdBackend, montgomery_simd, simd_backend};
use super::{FormalPowerSeriesCoefficient, MIntConvert, gcd};
use std::hint::black_box;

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
    #[inline]
    pub fn coefficients(
        &self,
        data: &[T],
        deg: usize,
        direct: usize,
        initial: impl FnOnce() -> T,
    ) -> Option<Vec<T>> {
        let data = &data[..deg.min(data.len())];
        if data.len() <= 1 {
            let mut f = vec![T::zero(); deg];
            f[0] = initial();
            return Some(f);
        }
        let modulus = <T::Base as MIntConvert<usize>>::mod_into();
        let direct = if modulus < 1 << 30 && deg <= modulus {
            direct
        } else {
            0
        };
        if deg <= direct.min(16) {
            return Some(self.direct::<16>(data, deg, initial(), deg));
        }
        if deg <= direct.min(64) {
            return Some(self.direct::<64>(data, deg, initial(), deg));
        }
        let mut degrees = Vec::new();
        let mut step = 0;
        for (i, a) in data.iter().enumerate().skip(1) {
            if !a.is_zero() {
                degrees.push(i);
                if degrees.len() > 16 {
                    return (deg <= direct).then(|| {
                        if deg <= 256 {
                            self.direct::<256>(data, deg, initial(), deg)
                        } else {
                            self.direct::<2048>(data, deg, initial(), deg)
                        }
                    });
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

    #[inline]
    pub fn direct<const N: usize>(
        &self,
        data: &[T],
        deg: usize,
        initial: T,
        capacity: usize,
    ) -> Vec<T> {
        // AVX-512 is faster here but slows down the transforms that run afterwards.
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 is available on this CPU.
            return unsafe { self.direct_avx2::<N>(data, deg, initial, capacity) };
        }
        self.direct_inner::<N>(data, deg, initial, capacity)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn direct_avx2<const N: usize>(
        &self,
        data: &[T],
        deg: usize,
        initial: T,
        capacity: usize,
    ) -> Vec<T> {
        self.direct_inner::<N>(data, deg, initial, capacity)
    }

    #[inline(always)]
    fn direct_inner<const N: usize>(
        &self,
        data: &[T],
        deg: usize,
        initial: T,
        capacity: usize,
    ) -> Vec<T> {
        let modulus = <T::Base as MIntConvert<usize>>::mod_into();
        let m = modulus as u64;
        let scale = match self {
            Self::Inv => initial.clone().into() as u64,
            Self::Exp => 1,
            _ if data[0].is_one() => 1,
            _ => (T::one() / &data[0]).into() as u64,
        };
        let mut f = [0u64; N];
        let mut a = [0u32; N];
        let mut b = [0u32; N];
        let mut inverse = [0u64; N];
        let mut out = Vec::with_capacity(capacity);
        f[0] = initial.into() as u64;
        if !matches!(self, Self::Inv) {
            inverse[1] = 1;
            for i in 2..deg {
                inverse[i] = (m - m / i as u64) * inverse[modulus % i] % m;
            }
        }
        for (j, x) in data.iter().enumerate().skip(1) {
            let x = x.clone().into() as u64 * scale % m;
            match self {
                Self::Inv | Self::Log => {
                    a[j] = (m - x) as u32;
                    if matches!(self, Self::Log) {
                        f[j] = j as u64 * x;
                    }
                }
                Self::Exp => a[j] = (j as u64 * x % m) as u32,
                Self::Pow(k) => {
                    a[j] = (j as u64 * x % m * k.clone().into() as u64 % m) as u32;
                    b[j] = x as u32;
                }
            }
        }
        // At most eight new products fit above 2^33 m. For N <= 16 the
        // log seed j*x and at most 15 products are each below 2^60.
        let block = if matches!(self, Self::Pow(_)) { 4 } else { 8 };
        if matches!(self, Self::Log) {
            out.push(T::zero());
        }
        for i in out.len()..deg {
            let mut v = f[i] % m;
            if matches!(self, Self::Exp | Self::Pow(_)) && i != 0 {
                v = v * inverse[i] % m;
            }
            let len = (deg - i).min(data.len());
            let rest = &mut f[i + 1..i + len];
            // Without black_box, LLVM loses the 32-bit range and emits full
            // 64-bit vector multiplications.
            let w = black_box(v as u32);
            if matches!(self, Self::Pow(_)) {
                let diff = black_box((m - i as u64 * v % m) as u32);
                for ((y, &x), &d) in rest.iter_mut().zip(&a[1..len]).zip(&b[1..len]) {
                    *y += w as u64 * x as u64 + diff as u64 * d as u64;
                }
            } else {
                for (y, &x) in rest.iter_mut().zip(&a[1..len]) {
                    *y += w as u64 * x as u64;
                }
            }
            if (N > 16 || matches!(self, Self::Pow(_))) && (i + 1) % block == 0 {
                for y in &mut f[i + 1..deg] {
                    *y = (*y).min(y.wrapping_sub(m << 33));
                }
            }
            if matches!(self, Self::Log) {
                v = v * inverse[i] % m;
            }
            out.push(T::from(v as usize));
        }
        out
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
