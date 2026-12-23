use super::{MInt, MIntConvert, One, Zero};
use std::cell::{Cell, OnceCell};

const CACHE_FROM: u32 = 23;

impl<M> MInt<M>
where
    M: MIntConvert<u32>,
{
    /// Returns the smaller square root modulo a prime, if it exists.
    pub fn sqrt(self) -> Option<Self> {
        let p = M::mod_into();
        let y = u32::from(self);
        if y <= 1 {
            return Some(self);
        }
        if is_nonresidue(y, p) {
            return None;
        }
        let s = (p - 1).trailing_zeros();
        let x = match s {
            1 => self.pow((p / 4 + 1) as usize),
            2 => {
                // Atkin's formula gives z/2. Choose the even representative before halving.
                let a = self + self;
                let t = a.pow((p / 8) as usize);
                let x = a * t;
                let z = u32::from(x * (t * x - Self::one()));
                return Some(Self::from(if z & 1 == 0 { z / 2 } else { (p - z) / 2 }));
            }
            _ => tonelli_shanks(self, p, s),
        };
        Some(if u32::from(x) <= p / 2 { x } else { -x })
    }

    /// Distinct roots of ax² + bx + c over an odd prime field. None means every element.
    pub fn solve_quadratic(a: Self, b: Self, c: Self) -> Option<Vec<Self>> {
        if a == Self::zero() {
            if b != Self::zero() {
                return Some(vec![-c / b]);
            }
            return (c != Self::zero()).then(Vec::new);
        }
        let twice = a + a;
        let Some(d) = (b * b - twice * (c + c)).sqrt() else {
            return Some(Vec::new());
        };
        let inv = twice.inv();
        let x = (d - b) * inv;
        if d == Self::zero() {
            Some(vec![x])
        } else {
            Some(vec![x, -(d + b) * inv])
        }
    }
}

fn tonelli_shanks<M>(y: MInt<M>, p: u32, s: u32) -> MInt<M>
where
    M: MIntConvert<u32>,
{
    const WIDTH: u32 = 9;

    let one = MInt::one();
    let q = p >> s;
    let generator = || {
        let mut b = 3;
        while !is_nonresidue(b, p) {
            b += 2;
        }
        MInt::from(b)
    };
    let mut g = one;
    let t = if s < CACHE_FROM {
        // Compute y^((q-1)/2) and b^q together using the same exponent bits.
        let mut a = y;
        g = generator();
        let mut h = g * g;
        let mut t = one;
        let mut e = q / 2;
        while e != 0 {
            if e & 1 != 0 {
                t *= a;
                g *= h;
            }
            a *= a;
            h *= h;
            e >>= 1;
        }
        t
    } else {
        y.pow((q / 2) as usize)
    };

    let mut x = t * y;
    let mut w = t * x;
    // roots[i] has order 2^i. Fill the array only on the first cache miss.
    let mut roots = [one; 32];
    let mut shift = s.saturating_sub(WIDTH);
    // x² = y w. Correct w^(2^shift) in a subgroup of order at most 2^WIDTH.
    while w != one {
        let mut v = w;
        for _ in 0..shift {
            v *= v;
        }
        let key = u32::from(v);
        let mut correct = || {
            if roots[1] == one {
                if g == one {
                    g = generator().pow(q as usize);
                }
                for i in (1..=s).rev() {
                    roots[i as usize] = g;
                    g *= g;
                }
            }
            let mut c = one;
            while v != one {
                let mut z = v;
                let mut k = 1;
                while z != -one {
                    z *= z;
                    k += 1;
                }
                // v has order 2^k. Each step strictly decreases k.
                c *= roots[(k + shift + 1) as usize];
                v *= roots[k as usize];
            }
            c
        };
        let c = if s < CACHE_FROM {
            correct()
        } else {
            // p = 1 mod 2^s, so p + shift encodes both values without overflow.
            cached_correction(p + shift, key, correct)
        };
        x *= c;
        if shift == 0 {
            break;
        }
        w *= c * c;
        shift = shift.saturating_sub(WIDTH);
    }
    x
}

fn cached_correction<M>(tag: u32, y: u32, compute: impl FnOnce() -> MInt<M>) -> MInt<M>
where
    M: MIntConvert<u32>,
{
    const SIZE: usize = 8192;
    const BLOCK: usize = 128;
    type Entry = Cell<(u32, u32, u32)>;
    thread_local! {
        static CACHE: [OnceCell<Vec<Entry>>; SIZE / BLOCK] =
            const { [const { OnceCell::new() }; SIZE / BLOCK] };
    }
    CACHE.with(|blocks| {
        let hash = (y ^ tag.rotate_left(13)).wrapping_mul(0x9e3779b9);
        let start = (hash >> (32 - SIZE.ilog2())) as usize;
        let cache = blocks[start / BLOCK].get_or_init(|| vec![Entry::default(); BLOCK]);
        let start = start % BLOCK;
        let mut slot = &cache[start];
        for i in 0..4 {
            let entry = &cache[(start + i) % BLOCK];
            let (m, v, x) = entry.get();
            if (m, v) == (tag, y) {
                return MInt::from(x);
            }
            if m == 0 {
                slot = entry;
                break;
            }
        }
        let x = compute();
        slot.set((tag, y, u32::from(x)));
        x
    })
}

// Binary Jacobi symbol for 0 < x < p. The first division also handles small bases.
fn is_nonresidue(mut x: u32, mut p: u32) -> bool {
    // Bit 1 tracks the sign changes from powers of two and quadratic reciprocity.
    let k = x.trailing_zeros();
    x >>= k;
    let mut sign = ((k << 1) & (p ^ (p >> 1))) ^ (x & p);
    (x, p) = (p % x, x);
    while x != 0 {
        let k = x.trailing_zeros();
        x >>= k;
        sign ^= (k << 1) & (p ^ (p >> 1));
        sign ^= if x < p { x & p } else { 0 };
        (x, p) = (x.abs_diff(p), x.min(p));
    }
    sign & 2 != 0
}

#[cfg(test)]
mod tests {
    use crate::{
        math::{PrimeList, mod_pow},
        num::{mint_basic::DynMIntU32 as M, montgomery::MInt998244353},
        tools::Xorshift,
    };

    #[test]
    fn test_quadratic() {
        for p in [3u32, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53] {
            M::set_mod(p);
            for a in 0..p {
                for b in 0..p {
                    for c in 0..p {
                        let expected: Vec<_> = (0..p)
                            .filter(|&x| (a * x * x + b * x + c) % p == 0)
                            .collect();
                        match M::solve_quadratic(M::from(a), M::from(b), M::from(c)) {
                            None => assert_eq!(expected.len(), p as usize),
                            Some(roots) => {
                                let mut actual: Vec<u32> =
                                    roots.into_iter().map(u32::from).collect();
                                actual.sort_unstable();
                                assert_eq!(actual, expected);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_sqrt() {
        for p in PrimeList::new(1024).primes() {
            M::set_mod(p);
            let mut roots = vec![None; p as usize];
            for x in 0..=p / 2 {
                roots[(x * x % p) as usize] = Some(x);
            }
            for (y, root) in roots.into_iter().enumerate() {
                assert_eq!(M::from(y).sqrt().map(u32::from), root, "{y} {p}");
            }
        }
        let mut rng = Xorshift::default();
        for p in [
            65537u32, 975175681, 985661441, 998244353, 754974721, 167772161, 469762049, 3892314113,
            3489660929, 3221225473, 4294967291,
        ] {
            M::set_mod(p);
            for y in [0, 1, p / 2, p - 2, p - 1]
                .into_iter()
                .chain(rng.random_iter(..p).take(8192))
            {
                let root = M::from(y).sqrt().map(u32::from);
                if let Some(x) = root {
                    assert!(x <= p / 2);
                    assert_eq!(x as u64 * x as u64 % p as u64, y as u64);
                } else {
                    assert_eq!(mod_pow(y as u64, (p / 2) as u64, p as u64), p as u64 - 1);
                }
                if p == 998244353 {
                    assert_eq!(MInt998244353::from(y).sqrt().map(u32::from), root);
                }
            }
        }
    }
}
