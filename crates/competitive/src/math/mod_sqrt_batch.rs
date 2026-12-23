use super::{BarrettReduction, mod_pow};
use std::collections::HashMap;

/// One square root for each (y, p) with y < p and prime p, or None for a non-residue.
pub fn mod_sqrt_batch(queries: &[(u32, u32)]) -> Vec<Option<u32>> {
    let mut answers = vec![None; queries.len()];
    let mut tables = vec![Vec::new(); 1024];
    let mut groups = HashMap::<u32, Vec<usize>>::new();
    let mut pending = Vec::with_capacity(queries.len());
    for (i, &(y, p)) in queries.iter().enumerate() {
        if y == 0 {
            answers[i] = Some(0);
        } else if p < 1024 {
            let table = &mut tables[p as usize];
            if table.is_empty() {
                table.resize(p as usize, 0);
                for x in 1..=p / 2 {
                    table[(x * x % p) as usize] = x as u16;
                }
            }
            let x = table[y as usize];
            answers[i] = (x != 0).then_some(x as u32);
        } else if p >= 1 << 30 {
            let (root, error) = powers(y, p);
            answers[i] = correct(root, error, p);
        } else if (p - 1).trailing_zeros() >= 5 {
            groups.entry(p).or_default().push(i);
        } else {
            pending.push(i);
        }
    }
    for (p, indices) in groups {
        let s = (p - 1).trailing_zeros();
        if indices.len() < 1 << (s / 3) {
            pending.extend(indices);
            continue;
        }
        let table = Corrections::new(p);
        evaluate(queries, &indices, &mut answers, Some(&table));
    }
    evaluate(queries, &pending, &mut answers, None);
    answers
}

fn evaluate(
    queries: &[(u32, u32)],
    indices: &[usize],
    answers: &mut [Option<u32>],
    table: Option<&Corrections>,
) {
    #[cfg(target_arch = "x86_64")]
    let indices = if is_x86_feature_detected!("avx2") {
        #[target_feature(enable = "avx2")]
        fn run(
            queries: &[(u32, u32)],
            blocks: &[[usize; 64]],
            answers: &mut [Option<u32>],
            table: Option<&Corrections>,
        ) {
            for block in blocks {
                let values = block.map(|i| queries[i]);
                let (roots, errors, projected) = powers_block(values, table.map_or(0, |t| t.shift));
                for j in 0..64 {
                    let i = block[j];
                    let (x, w) = (roots[j], errors[j]);
                    let p = values[j].1;
                    answers[i] = if let Some(table) = table {
                        table.root(x, w, projected[j])
                    } else if p % 8 == 5 {
                        // With t=(2y)^((p-5)/8), x=2yt and w=2yt², a root is x(w-1)/2.
                        if w == 1 || w == p - 1 {
                            None
                        } else {
                            let z = (x as u64 * (w - 1) as u64 % p as u64) as u32;
                            Some((z + (z & 1) * p) >> 1)
                        }
                    } else {
                        correct(x, w, p)
                    };
                }
            }
        }
        let (blocks, rest) = indices.as_chunks();
        // SAFETY: The CPU supports AVX2.
        unsafe { run(queries, blocks, answers, table) };
        rest
    } else {
        indices
    };
    for &i in indices {
        let (y, p) = queries[i];
        let (root, error) = powers(y, p);
        answers[i] = if let Some(table) = table {
            let mut t = error as u64;
            for _ in 0..table.shift {
                t = table.reduction.rem(t * t);
            }
            table.root(root, error, t as u32)
        } else {
            correct(root, error, p)
        };
    }
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn powers_block<const N: usize>(
    values: [(u32, u32); N],
    shift: u32,
) -> ([u32; N], [u32; N], [u32; N]) {
    #[inline(always)]
    fn mul(a: u32, b: u32, p: u32, inv: u32) -> u32 {
        // a,b < 2p, p < 2^30, hence ab < p * 2^32 and the result is in [0, 2p).
        let product = a as u64 * b as u64;
        let m = (product as u32).wrapping_mul(inv);
        (product >> 32) as u32 + p - ((m as u64 * p as u64) >> 32) as u32
    }
    let modulus = values.map(|(_, p)| p);
    let mut inv = modulus;
    for _ in 0..4 {
        for i in 0..N {
            inv[i] = inv[i].wrapping_mul(2u32.wrapping_sub(modulus[i].wrapping_mul(inv[i])));
        }
    }
    let ys = values.map(|(y, p)| if p % 8 == 5 { 2 * y } else { y });
    let initial: [u32; N] =
        std::array::from_fn(|i| (((ys[i] as u64) << 32) % modulus[i] as u64) as u32);
    let mut base = initial;
    let mut t = modulus.map(|p| p.wrapping_neg() % p);
    let mut e = modulus.map(|p| ((p - 1) >> (p - 1).trailing_zeros()) / 2);
    let bits = 32 - e.iter().copied().max().unwrap().leading_zeros();
    for _ in 0..bits {
        for i in 0..N {
            let next = mul(t[i], base[i], modulus[i], inv[i]);
            if e[i] & 1 != 0 {
                t[i] = next;
            }
            base[i] = mul(base[i], base[i], modulus[i], inv[i]);
            e[i] >>= 1;
        }
    }
    let mut roots = [0; N];
    let mut errors = [0; N];
    let mut projected = [0; N];
    for i in 0..N {
        let p = modulus[i];
        let x = mul(t[i], ys[i], p, inv[i]);
        let w = mul(t[i], x, p, inv[i]);
        roots[i] = if x >= p { x - p } else { x };
        errors[i] = if w >= p { w - p } else { w };
    }
    if shift != 0 {
        for i in 0..N {
            let t2 = mul(t[i], t[i], modulus[i], inv[i]);
            projected[i] = mul(initial[i], t2, modulus[i], inv[i]);
        }
        for _ in 0..shift {
            for i in 0..N {
                projected[i] = mul(projected[i], projected[i], modulus[i], inv[i]);
            }
        }
        for i in 0..N {
            let x = mul(projected[i], 1, modulus[i], inv[i]);
            projected[i] = if x >= modulus[i] { x - modulus[i] } else { x };
        }
    }
    (roots, errors, projected)
}

fn powers(y: u32, p: u32) -> (u32, u32) {
    let q = (p - 1) >> (p - 1).trailing_zeros();
    let t = mod_pow(y as u64, (q / 2) as u64, p as u64);
    let root = y as u64 * t % p as u64;
    (root as u32, (root * t % p as u64) as u32)
}

fn generator(p: u32) -> u32 {
    let s = (p - 1).trailing_zeros();
    // For p = 1 mod 8, reciprocity rules out 2 and many small odd bases.
    for a in 2.. {
        if s >= 3
            && (a % 2 == 0
                || (a == 3 && p % 3 == 1)
                || (a == 5 && matches!(p % 5, 1 | 4))
                || (a == 7 && matches!(p % 7, 1 | 2 | 4))
                || (a > 7 && (a % 3 == 0 || a % 5 == 0 || a % 7 == 0)))
        {
            continue;
        }
        let g = mod_pow(a, ((p - 1) >> s) as u64, p as u64);
        let mut x = g;
        for _ in 1..s {
            x = x * x % p as u64;
        }
        if x != 1 {
            return g as u32;
        }
    }
    unreachable!()
}

fn correct(mut x: u32, mut w: u32, p: u32) -> Option<u32> {
    let mut s = (p - 1).trailing_zeros();
    let mut g = 0;
    let mul = |a: u32, b: u32| (a as u64 * b as u64 % p as u64) as u32;
    while w != 1 {
        let mut t = w;
        let mut k = 0;
        while t != 1 {
            t = mul(t, t);
            k += 1;
        }
        if k == s {
            return None;
        }
        if g == 0 {
            g = generator(p);
        }
        for _ in k + 1..s {
            g = mul(g, g);
        }
        x = mul(x, g);
        g = mul(g, g);
        w = mul(w, g);
        s = k;
    }
    Some(x)
}

// Split the exponent in the 2-Sylow group into two digits. The same
// subgroup table decodes both digits of y^q, where p - 1 = 2^s q.
struct Corrections {
    reduction: BarrettReduction<u64>,
    shift: u32,
    slots: Vec<(u32, usize)>,
    low: Vec<u32>,
    high: Vec<u32>,
}

impl Corrections {
    fn new(p: u32) -> Self {
        let s = (p - 1).trailing_zeros();
        let shift = s / 2;
        let len = 1 << (s - shift);
        let g = generator(p) as u64;
        let inv = mod_pow(g, p as u64 - 2, p as u64);
        let stride = mod_pow(inv, 1 << (shift - 1), p as u64);
        let base = mod_pow(g, 1 << shift, p as u64);
        let mut slots = vec![(0, 0); len * 4];
        let mut low = vec![1; len];
        let mut high = vec![1; len];
        let mut w = 1;
        for i in 0..len {
            let mut j = w as usize & (slots.len() - 1);
            while slots[j].0 != 0 {
                j = (j + 1) & (slots.len() - 1);
            }
            slots[j] = (w as u32, i);
            w = w * base % p as u64;
            if i != 0 {
                low[i] = (low[i - 1] as u64 * inv % p as u64) as u32;
                high[i] = (high[i - 1] as u64 * stride % p as u64) as u32;
            }
        }
        Self {
            reduction: BarrettReduction::new(p as u64),
            shift,
            slots,
            low,
            high,
        }
    }

    fn digit(&self, x: u32) -> usize {
        let mask = self.slots.len() - 1;
        let mut i = x as usize & mask;
        while self.slots[i].0 != x {
            i = (i + 1) & mask;
        }
        self.slots[i].1
    }

    fn root(&self, x: u32, w: u32, projected: u32) -> Option<u32> {
        let br = self.reduction;
        let j = self.digit(projected);
        if j & 1 != 0 {
            return None;
        }
        let rest = br.rem(w as u64 * self.low[j] as u64) as u32;
        let x = br.rem(x as u64 * self.low[j / 2] as u64);
        Some(br.rem(x * self.high[self.digit(rest)] as u64) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{math::PrimeList, tools::Xorshift};

    #[test]
    fn test_mod_sqrt_batch() {
        let mut rng = Xorshift::default();
        let mut queries = Vec::new();
        let mut expected = Vec::new();
        for p in PrimeList::new(2053).primes() {
            let mut exists = vec![false; p as usize];
            for x in 0..p {
                exists[(x * x % p) as usize] = true;
            }
            for y in 0..p {
                queries.push((y, p));
            }
            expected.extend(exists);
        }
        for p in [
            65537u32, 167772161, 998244353, 999999937, 1073741789, 1073741827, 4294967291,
        ] {
            for y in [0, 1, p - 1, p - 2]
                .into_iter()
                .chain(rng.random_iter(..p).take(4096))
            {
                queries.push((y, p));
                expected.push(y == 0 || mod_pow(y as u64, (p / 2) as u64, p as u64) == 1);
            }
        }
        for n in [0, 1, 63, 64, 65, 255, 256, 257, queries.len()] {
            let start = if n == queries.len() {
                0
            } else {
                queries.len() - 8192 - 4096
            };
            let inputs = &queries[start..start + n];
            let answers = mod_sqrt_batch(inputs);
            assert_eq!(answers.len(), n);
            for (i, (&(y, p), answer)) in inputs.iter().zip(answers).enumerate() {
                assert_eq!(answer.is_some(), expected[start + i], "{y} {p}");
                if let Some(x) = answer {
                    assert!(x < p);
                    assert_eq!(x as u64 * x as u64 % p as u64, y as u64, "{y} {p}");
                }
            }
        }
    }
}
