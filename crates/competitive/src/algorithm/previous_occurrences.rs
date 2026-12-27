use super::{FibonacciHasheru64, prefetch_block};
use std::hash::{BuildHasher, Hash};

/// For each element, yields the index of the previous equal element, if any.
pub fn previous_occurrences<T>(a: &[T]) -> impl Iterator<Item = Option<usize>> + '_
where
    T: Eq + Hash,
{
    let last = vec![0u32; (2 * a.len()).next_power_of_two()];
    let shift = 64 - last.len().ilog2();
    let hasher = FibonacciHasheru64::randomized();
    let bucket = move |x: &T| (hasher.hash_one(x) >> shift) as usize;
    let mut slots = [0; 32];
    a.iter().enumerate().scan(last, move |last, (i, x)| {
        if i % slots.len() == 0 {
            for (slot, x) in slots.iter_mut().zip(&a[i..]) {
                *slot = bucket(x);
                prefetch_block(&last[*slot]);
            }
        }
        let mut slot = slots[i % slots.len()];
        while last[slot] != 0 && a[last[slot] as usize - 1] != *x {
            slot = (slot + 1) & (last.len() - 1);
        }
        let previous = std::mem::replace(&mut last[slot], i as u32 + 1);
        Some((previous as usize).checked_sub(1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::Hasher;

    #[derive(PartialEq, Eq)]
    struct Key(u64, usize);

    impl Hash for Key {
        fn hash<H: Hasher>(&self, state: &mut H) {
            state.write_u64(self.0);
        }
    }

    #[test]
    fn test_previous_occurrences() {
        for n in [0, 1, 31, 32, 33, 63, 64, 65, 1024] {
            for hashes in [[1 << 62; 2], [3 << 62; 2], [1 << 62, 3 << 62]] {
                let a: Vec<_> = (0..n)
                    .map(|i| {
                        let id = i % 67;
                        Key(hashes[id % 2], id)
                    })
                    .collect();
                let expected = (0..n).map(|i| a[..i].iter().rposition(|x| x == &a[i]));
                assert!(previous_occurrences(&a).eq(expected));
            }
        }
    }
}
