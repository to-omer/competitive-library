use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasher, BuildHasherDefault, Hasher, RandomState},
};

#[cfg(target_pointer_width = "32")]
pub type FibonacciHasher = FibonacciHasheru32;
#[cfg(not(target_pointer_width = "32"))]
pub type FibonacciHasher = FibonacciHasheru64;
/// Slow if keys agree in many low bits, such as multiples of a power of two and strings of digits.
/// Use `HashMap::with_hasher(FibonacciHasheru64::randomized())` for them.
pub type FibHashMap<K, V> = HashMap<K, V, BuildHasherDefault<FibonacciHasher>>;
pub type FibHashSet<V> = HashSet<V, BuildHasherDefault<FibonacciHasher>>;

#[derive(Debug, Default)]
pub struct FibonacciHasheru32 {
    hash: u32,
}
impl FibonacciHasheru32 {
    const A: u32 = 2654435769;
    const B: u32 = 5;
    fn push(&mut self, x: u32) {
        self.hash = (self.hash.rotate_right(Self::B) ^ x).wrapping_mul(Self::A);
    }
}
impl Hasher for FibonacciHasheru32 {
    fn finish(&self) -> u64 {
        self.hash as u64
    }
    fn write(&mut self, mut bytes: &[u8]) {
        if bytes.len() % 4 >= 2 {
            let (chunk, rest) = bytes.split_first_chunk::<2>().unwrap();
            self.push(u16::from_ne_bytes(*chunk) as u32);
            bytes = rest;
        }
        if bytes.len() % 2 >= 1 {
            let (chunk, rest) = bytes.split_first_chunk::<1>().unwrap();
            self.push(u8::from_ne_bytes(*chunk) as u32);
            bytes = rest;
        }
        for chunk in bytes.as_chunks::<4>().0 {
            self.push(u32::from_ne_bytes(*chunk));
        }
    }
    fn write_u8(&mut self, i: u8) {
        self.push(i as u32)
    }
    fn write_u16(&mut self, i: u16) {
        self.push(i as u32)
    }
    fn write_u32(&mut self, i: u32) {
        self.push(i)
    }
    fn write_u64(&mut self, i: u64) {
        self.push(i as u32);
        self.push((i >> 32) as u32);
    }
    fn write_u128(&mut self, i: u128) {
        self.push(i as u32);
        self.push((i >> 32) as u32);
        self.push((i >> 64) as u32);
        self.push((i >> 96) as u32);
    }
    #[cfg(target_pointer_width = "32")]
    fn write_usize(&mut self, i: usize) {
        self.write_u32(i as u32)
    }
    #[cfg(target_pointer_width = "64")]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64)
    }
    fn write_i8(&mut self, i: i8) {
        self.write_u8(i as u8)
    }
    fn write_i16(&mut self, i: i16) {
        self.write_u16(i as u16)
    }
    fn write_i32(&mut self, i: i32) {
        self.write_u32(i as u32)
    }
    fn write_i64(&mut self, i: i64) {
        self.write_u64(i as u64)
    }
    fn write_i128(&mut self, i: i128) {
        self.write_u128(i as u128)
    }
    fn write_isize(&mut self, i: isize) {
        self.write_usize(i as usize)
    }
}

#[derive(Debug, Default, Clone)]
pub struct FibonacciHasheru64 {
    hash: u64,
    multiplier: u64,
}
impl FibonacciHasheru64 {
    const B: u32 = 5;
    /// A `BuildHasher` that mixes both halves of each product with a random multiplier.
    pub fn randomized() -> Self {
        Self {
            hash: 0,
            multiplier: RandomState::new().build_hasher().finish() | 1,
        }
    }
    fn push(&mut self, x: u64) {
        let word = self.hash.rotate_right(Self::B) ^ x;
        // Random multipliers are odd, so zero selects the original Fibonacci hash.
        if self.multiplier == 0 {
            self.hash = word.wrapping_mul(11400714819323198485);
        } else {
            let product = word as u128 * self.multiplier as u128;
            self.hash = (product as u64).wrapping_sub((product >> 64) as u64);
        }
    }
}
impl BuildHasher for FibonacciHasheru64 {
    type Hasher = Self;
    fn build_hasher(&self) -> Self {
        Self {
            hash: 0,
            multiplier: self.multiplier,
        }
    }
}
impl Hasher for FibonacciHasheru64 {
    fn finish(&self) -> u64 {
        self.hash
    }
    fn write(&mut self, mut bytes: &[u8]) {
        if self.multiplier != 0 && bytes.len() >= 8 {
            // The last word can overlap the previous one. Hash the length to
            // distinguish inputs with the same sequence of overlapping words.
            self.push(bytes.len() as u64);
            for chunk in bytes[..bytes.len() - 1].as_chunks::<8>().0 {
                self.push(u64::from_ne_bytes(*chunk));
            }
            self.push(u64::from_ne_bytes(*bytes.last_chunk().unwrap()));
            return;
        }
        if bytes.len() % 8 >= 4 {
            let (chunk, rest) = bytes.split_first_chunk::<4>().unwrap();
            self.push(u32::from_ne_bytes(*chunk) as u64);
            bytes = rest;
        }
        if bytes.len() % 4 >= 2 {
            let (chunk, rest) = bytes.split_first_chunk::<2>().unwrap();
            self.push(u16::from_ne_bytes(*chunk) as u64);
            bytes = rest;
        }
        if bytes.len() % 2 >= 1 {
            let (chunk, rest) = bytes.split_first_chunk::<1>().unwrap();
            self.push(u8::from_ne_bytes(*chunk) as u64);
            bytes = rest;
        }
        for chunk in bytes.as_chunks::<8>().0 {
            self.push(u64::from_ne_bytes(*chunk));
        }
    }
    fn write_u8(&mut self, i: u8) {
        self.push(i as u64)
    }
    fn write_u16(&mut self, i: u16) {
        self.push(i as u64)
    }
    fn write_u32(&mut self, i: u32) {
        self.push(i as u64)
    }
    fn write_u64(&mut self, i: u64) {
        self.push(i);
    }
    fn write_u128(&mut self, i: u128) {
        self.push(i as u64);
        self.push((i >> 64) as u64);
    }
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64)
    }
    fn write_i8(&mut self, i: i8) {
        self.write_u8(i as u8)
    }
    fn write_i16(&mut self, i: i16) {
        self.write_u16(i as u16)
    }
    fn write_i32(&mut self, i: i32) {
        self.write_u32(i as u32)
    }
    fn write_i64(&mut self, i: i64) {
        self.write_u64(i as u64)
    }
    fn write_i128(&mut self, i: i128) {
        self.write_u128(i as u128)
    }
    fn write_isize(&mut self, i: isize) {
        self.write_usize(i as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use std::collections::BTreeSet;

    #[test]
    fn test_hash_slice() {
        const Q: usize = 50_000;

        let mut rng = Xorshift::default();
        let mut fh = FibHashSet::default();
        let mut rh = HashSet::new();
        for _ in 0..Q {
            let n = rng.random(0..20);
            let a: Vec<_> = rng
                .random_iter(0u64..)
                .take(n)
                .map(|x| (x, x.to_string()))
                .collect();
            fh.insert(a.to_vec());
            rh.insert(a.to_vec());
        }

        let fh = fh.into_iter().collect::<BTreeSet<_>>();
        let rh = rh.into_iter().collect::<BTreeSet<_>>();
        assert_eq!(fh, rh);
    }

    #[test]
    fn test_hash_collisions() {
        // The default multiplier spreads consecutive integers evenly over the high bits.
        let builder = BuildHasherDefault::<FibonacciHasheru64>::default();
        let mut count = vec![0; 1 << 16];
        for i in 0..1u64 << 16 {
            count[(builder.hash_one(i) >> 48) as usize] += 1;
        }
        assert!(count.into_iter().all(|c| c <= 2));

        let builders: [_; 4] = std::array::from_fn(|_| FibonacciHasheru64::randomized());
        let hashes = builders.each_ref().map(|h| h.hash_one(1u64));
        assert!(hashes.iter().any(|&x| x != hashes[0]));

        // A collision must not persist across independent multipliers.
        let mut seen = HashSet::new();
        for j in 1..=8 {
            seen.clear();
            for a in 0..1u64 << j {
                for b in 0..1u64 << j {
                    let key = (a << (64 - j), b << (59 - j));
                    assert!(seen.insert(builders.each_ref().map(|h| h.hash_one(key))));
                }
            }
        }
        seen.clear();
        for i in 0..=u64::BITS {
            let x = u64::MAX.checked_shr(i).unwrap_or_default();
            assert!(seen.insert(builders.each_ref().map(|h| h.hash_one((x, x)))));
        }
        seen.clear();
        for mask in 0..=u16::MAX {
            let key: [u64; 32] =
                std::array::from_fn(|i| ((mask >> (i / 2)) as u64 & 1) << (63 - 5 * (i % 2)));
            assert!(seen.insert(builders.each_ref().map(|h| h.hash_one(key))));
        }
        seen.clear();
        for n in 8..=32 {
            for i in 0..=n {
                let bytes: Vec<_> = (0..n).map(|j| u8::from(i == j)).collect();
                assert!(seen.insert(builders.each_ref().map(|h| {
                    let mut state = h.build_hasher();
                    state.write(&bytes);
                    state.finish()
                })));
            }
        }
    }
}
