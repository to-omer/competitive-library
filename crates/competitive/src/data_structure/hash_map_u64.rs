use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    iter::Map,
    ops::Index,
    slice::{Iter, IterMut},
    vec::{Drain, IntoIter},
};

/// A linear-probing map for `u64` keys independent of the random seed.
/// The compact index supports at most `u32::MAX` entries.
#[derive(Debug, Clone)]
pub struct HashMapU64<V> {
    // Zero is vacant. The low bits hold a one-based index, the rest a hash fingerprint.
    slots: Vec<u32>,
    entries: Vec<(u64, V)>,
    mask: u32,
    seed: u64,
}

#[derive(Debug)]
pub struct HashMapU64Entry<'a, V> {
    map: &'a mut HashMapU64<V>,
    key: u64,
    bucket: usize,
    tag: u32,
    index: Option<usize>,
}

impl<V> HashMapU64<V> {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let size = Self::table_size(capacity);
        Self {
            slots: vec![0; size],
            entries: Vec::with_capacity(size / 2 - 1),
            mask: (size / 2 - 1) as u32,
            seed: RandomState::new().build_hasher().finish(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.mask as usize
    }

    pub fn reserve(&mut self, additional: usize) {
        let capacity = self.len().checked_add(additional).unwrap();
        if capacity <= self.capacity() {
            return;
        }
        let size = Self::table_size(capacity);
        self.entries.reserve_exact(size / 2 - 1 - self.len());
        self.slots = vec![0; size];
        self.mask = (size / 2 - 1) as u32;
        for (index, &(key, _)) in self.entries.iter().enumerate() {
            let (bucket, tag, _) = self.find(key);
            self.slots[bucket] = tag | (index as u32 + 1);
        }
    }

    pub fn clear(&mut self) {
        self.slots.fill(0);
        self.entries.clear();
    }

    pub fn get(&self, key: &u64) -> Option<&V> {
        let (_, _, slot) = self.find(*key);
        Some(&self.entries[self.entry_index(slot)?].1)
    }

    pub fn get_mut(&mut self, key: &u64) -> Option<&mut V> {
        let (_, _, slot) = self.find(*key);
        let index = self.entry_index(slot)?;
        Some(&mut self.entries[index].1)
    }

    pub fn get_key_value(&self, key: &u64) -> Option<(&u64, &V)> {
        let (_, _, slot) = self.find(*key);
        let (key, value) = &self.entries[self.entry_index(slot)?];
        Some((key, value))
    }

    pub fn contains_key(&self, key: &u64) -> bool {
        self.get(key).is_some()
    }

    pub fn entry(&mut self, key: u64) -> HashMapU64Entry<'_, V> {
        let (bucket, tag, slot) = self.find(key);
        let index = self.entry_index(slot);
        HashMapU64Entry {
            map: self,
            key,
            bucket,
            tag,
            index,
        }
    }

    pub fn insert(&mut self, key: u64, value: V) -> Option<V> {
        let (bucket, tag, slot) = self.find(key);
        if let Some(index) = self.entry_index(slot) {
            return Some(std::mem::replace(&mut self.entries[index].1, value));
        }
        self.insert_vacant(bucket, tag, key, value);
        None
    }

    pub fn remove(&mut self, key: &u64) -> Option<V> {
        self.remove_entry(key).map(|(_, value)| value)
    }

    pub fn remove_entry(&mut self, key: &u64) -> Option<(u64, V)> {
        let (mut hole, _, slot) = self.find(*key);
        let index = self.entry_index(slot)?;
        let wrap = self.slots.len() - 1;
        let mut next = (hole + 1) & wrap;
        while self.slots[next] != 0 {
            let slot = self.slots[next];
            let other = self.entries[(slot & self.mask) as usize - 1].0;
            let home = self.hash(other).0;
            // Only move entries whose cyclic probe path crosses the hole.
            if (hole.wrapping_sub(home) & wrap) < (next.wrapping_sub(home) & wrap) {
                self.slots[hole] = slot;
                hole = next;
            }
            next = (next + 1) & wrap;
        }
        self.slots[hole] = 0;
        if index + 1 != self.len() {
            let (bucket, tag, _) = self.find(self.entries.last().unwrap().0);
            self.slots[bucket] = tag | (index as u32 + 1);
        }
        Some(self.entries.swap_remove(index))
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&u64, &V)> {
        self.into_iter()
    }

    pub fn iter_mut(&mut self) -> impl ExactSizeIterator<Item = (&u64, &mut V)> {
        self.into_iter()
    }

    pub fn keys(&self) -> impl ExactSizeIterator<Item = &u64> {
        self.entries.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = &V> {
        self.entries.iter().map(|(_, value)| value)
    }

    pub fn values_mut(&mut self) -> impl ExactSizeIterator<Item = &mut V> {
        self.entries.iter_mut().map(|(_, value)| value)
    }

    pub fn into_keys(self) -> impl ExactSizeIterator<Item = u64> {
        self.entries.into_iter().map(|(key, _)| key)
    }

    pub fn into_values(self) -> impl ExactSizeIterator<Item = V> {
        self.entries.into_iter().map(|(_, value)| value)
    }

    pub fn drain(&mut self) -> Drain<'_, (u64, V)> {
        self.slots.fill(0);
        self.entries.drain(..)
    }

    #[inline]
    fn entry_index(&self, slot: u32) -> Option<usize> {
        if slot == 0 {
            None
        } else {
            Some((slot & self.mask) as usize - 1)
        }
    }

    fn table_size(capacity: usize) -> usize {
        assert!(capacity <= u32::MAX as usize);
        capacity
            .checked_add(1)
            .unwrap()
            .checked_next_power_of_two()
            .unwrap()
            .checked_mul(2)
            .unwrap()
    }

    fn insert_vacant(&mut self, mut bucket: usize, mut tag: u32, key: u64, value: V) -> &mut V {
        if self.len() == self.capacity() {
            self.reserve(1);
            (bucket, tag, _) = self.find(key);
        }
        self.entries.push((key, value));
        self.slots[bucket] = tag | self.len() as u32;
        &mut self.entries.last_mut().unwrap().1
    }

    #[inline]
    fn hash(&self, key: u64) -> (usize, u32) {
        let product = u128::from(key ^ self.seed) * 0xa076_1d64_78bd_642f;
        let hash = product as u64 ^ (product >> 64) as u64;
        (
            hash.rotate_right(32) as usize & (self.slots.len() - 1),
            hash as u32,
        )
    }

    #[inline]
    fn find(&self, key: u64) -> (usize, u32, u32) {
        let (mut bucket, hash) = self.hash(key);
        let tag = hash & !self.mask;
        loop {
            let slot = self.slots[bucket];
            if slot == 0 {
                return (bucket, tag, 0);
            }
            if slot ^ hash <= self.mask {
                let index = (slot & self.mask) as usize - 1;
                if self.entries[index].0 == key {
                    return (bucket, tag, slot);
                }
            }
            bucket = (bucket + 1) & (self.slots.len() - 1);
        }
    }
}

impl<'a, V> HashMapU64Entry<'a, V> {
    pub fn key(&self) -> &u64 {
        &self.key
    }

    pub fn and_modify<F>(self, f: F) -> Self
    where
        F: FnOnce(&mut V),
    {
        if let Some(index) = self.index {
            f(&mut self.map.entries[index].1);
        }
        self
    }

    pub fn or_insert(self, default: V) -> &'a mut V {
        self.or_insert_with(|| default)
    }

    pub fn or_default(self) -> &'a mut V
    where
        V: Default,
    {
        self.or_insert_with(V::default)
    }

    pub fn or_insert_with<F>(self, default: F) -> &'a mut V
    where
        F: FnOnce() -> V,
    {
        self.or_insert_with_key(|_| default())
    }

    pub fn or_insert_with_key<F>(self, default: F) -> &'a mut V
    where
        F: FnOnce(&u64) -> V,
    {
        if let Some(index) = self.index {
            return &mut self.map.entries[index].1;
        }
        self.map
            .insert_vacant(self.bucket, self.tag, self.key, default(&self.key))
    }
}

impl<V> Default for HashMapU64<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> Index<&u64> for HashMapU64<V> {
    type Output = V;
    fn index(&self, key: &u64) -> &V {
        self.get(key).unwrap()
    }
}

impl<V> Extend<(u64, V)> for HashMapU64<V> {
    fn extend<T>(&mut self, iter: T)
    where
        T: IntoIterator<Item = (u64, V)>,
    {
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}

impl<V> FromIterator<(u64, V)> for HashMapU64<V> {
    fn from_iter<T>(iter: T) -> Self
    where
        T: IntoIterator<Item = (u64, V)>,
    {
        let iter = iter.into_iter();
        let mut map = Self::with_capacity(iter.size_hint().0);
        map.extend(iter);
        map
    }
}

impl<V> IntoIterator for HashMapU64<V> {
    type Item = (u64, V);
    type IntoIter = IntoIter<Self::Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<'a, V> IntoIterator for &'a HashMapU64<V> {
    type Item = (&'a u64, &'a V);
    type IntoIter = Map<Iter<'a, (u64, V)>, fn(&'a (u64, V)) -> Self::Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter().map(|(key, value)| (key, value))
    }
}

impl<'a, V> IntoIterator for &'a mut HashMapU64<V> {
    type Item = (&'a u64, &'a mut V);
    type IntoIter = Map<IterMut<'a, (u64, V)>, fn(&'a mut (u64, V)) -> Self::Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter_mut().map(|(key, value)| (&*key, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Xorshift, testutil::integer_cases};
    use std::collections::HashMap;

    #[test]
    fn test_hash_map_u64() {
        let mut map = HashMapU64::new();
        let mut expected = HashMap::new();
        let mut rng = Xorshift::default();
        map.seed = rng.random(0u64..);
        for key in integer_cases(0..=u64::MAX).chain(rng.random_iter(0u64..).take(1 << 19)) {
            assert_eq!(map.insert(key, key), expected.insert(key, key));
        }
        for i in 0..1 << 21 {
            let key = match i % 4 {
                0 => 0,
                1 => u64::MAX,
                _ => rng.random(0..1u64 << 16) << 40,
            };
            assert_eq!(map.get(&key), expected.get(&key));
            assert_eq!(map.contains_key(&key), expected.contains_key(&key));
            match rng.random(0..8) {
                0 => assert_eq!(map.remove(&key), expected.remove(&key)),
                1 => assert_eq!(map.remove_entry(&key), expected.remove_entry(&key)),
                2 => assert_eq!(
                    map.get_mut(&key).map(|x| *x = i),
                    expected.get_mut(&key).map(|x| *x = i)
                ),
                3 => assert_eq!(
                    map.entry(key).and_modify(|x| *x ^= i).or_default(),
                    expected.entry(key).and_modify(|x| *x ^= i).or_default()
                ),
                4 => assert_eq!(
                    map.entry(key).or_insert(i),
                    expected.entry(key).or_insert(i)
                ),
                5 => assert_eq!(
                    map.entry(key).or_insert_with_key(|k| !k),
                    expected.entry(key).or_insert_with_key(|k| !k)
                ),
                _ => assert_eq!(map.insert(key, i), expected.insert(key, i)),
            }
            assert_eq!(map.len(), expected.len());
        }
        for (&key, value) in &expected {
            assert_eq!(map.get_key_value(&key), Some((&key, value)));
        }
        map.clear();
        assert!(map.is_empty());
        for key in expected.keys() {
            assert_eq!(map.get(key), None);
        }
    }

    #[test]
    fn test_wrapping_cluster() {
        let mut map = HashMapU64::with_capacity(7);
        map.seed = 0;
        let last = map.slots.len() - 1;
        let mut keys = (2..u64::MAX).filter(|&k| map.hash(k).0 == last);
        let a = keys.next().unwrap();
        let b = keys.next().unwrap();
        let c = keys.next().unwrap();
        let d = (2..u64::MAX).find(|&k| map.hash(k).0 == 0).unwrap();
        for key in [a, d, b, c, 0, u64::MAX, 1] {
            map.insert(key, key);
        }
        let capacity = map.capacity();
        assert_eq!(map.insert(b, 1), Some(b));
        assert_eq!(map.capacity(), capacity);
        assert_eq!(map.remove(&a), Some(a));
        assert_eq!(map.get(&a), None);
        assert_eq!(map.remove(&b), Some(1));
        for k in [d, c, 0, u64::MAX, 1] {
            assert_eq!(map[&k], k);
        }
        map.reserve(capacity);
        assert!(map.capacity() >= map.len() + capacity);
        for k in [d, c, 0, u64::MAX, 1] {
            assert_eq!(map.remove(&k), Some(k));
        }
        assert!(map.is_empty());
    }

    #[test]
    fn test_iteration() {
        let mut map: HashMapU64<_> = [
            (0, String::from("a")),
            (1, String::from("b")),
            (0, String::from("c")),
        ]
        .into_iter()
        .collect();
        assert_eq!(map.entry(2).key(), &2);
        map.entry(2).or_insert_with(|| String::from("d"));
        map.entry(0).or_insert_with(|| unreachable!());
        for (k, v) in map.iter_mut() {
            v.push_str(&k.to_string());
        }
        for v in map.values_mut() {
            v.push('!');
        }
        let expected = HashMap::from([
            (0, "c0!".to_owned()),
            (1, "b1!".to_owned()),
            (2, "d2!".to_owned()),
        ]);
        assert!(map.iter().eq(map.keys().zip(map.values())));
        assert!(map.clone().into_keys().eq(map.keys().copied()));
        assert!(map.clone().into_values().eq(map.values().cloned()));
        assert_eq!(map.clone().into_iter().collect::<HashMap<_, _>>(), expected);
        let capacity = map.capacity();
        assert_eq!(map.drain().collect::<HashMap<_, _>>(), expected);
        assert!(map.is_empty());
        assert_eq!(map.capacity(), capacity);
        map.extend(expected);
        assert!(map.drain().next().is_some());
        assert!(!map.contains_key(&0));
        assert!(map.is_empty());
    }
}
