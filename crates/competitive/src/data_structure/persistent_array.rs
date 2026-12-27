#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use]
pub struct PersistentArrayVersion(u32);

/// A persistent array with point assignments from any version.
#[derive(Clone, Debug)]
pub struct PersistentArray<T> {
    len: usize,
    depth: u32,
    base: PersistentArrayVersion,
    nodes: Vec<[u32; 8]>,
    values: Vec<T>,
}

impl<T> PersistentArray<T> {
    pub fn new(len: usize, value: T) -> Self {
        Self {
            len,
            depth: (usize::BITS - len.saturating_sub(1).leading_zeros()).div_ceil(3),
            base: PersistentArrayVersion(0),
            // Node zero points to itself at every level of the uniform initial tree.
            nodes: vec![[0; 8]],
            values: vec![value],
        }
    }

    pub fn base(&self) -> PersistentArrayVersion {
        self.base
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, version: PersistentArrayVersion, index: usize) -> &T {
        assert!(index < self.len);
        let mut node = version.0;
        for d in (0..self.depth).rev() {
            node = self.nodes[node as usize][index >> (3 * d) & 7];
        }
        &self.values[node as usize]
    }

    pub fn set(
        &mut self,
        version: PersistentArrayVersion,
        index: usize,
        value: T,
    ) -> PersistentArrayVersion {
        assert!(index < self.len);
        let leaf = self.values.len() as u32;
        self.values.push(value);
        if self.depth == 0 {
            return PersistentArrayVersion(leaf);
        }
        let root = self.nodes.len() as u32;
        self.nodes.reserve(self.depth as usize);
        let mut node = version.0;
        for d in (0..self.depth).rev() {
            let mut children = self.nodes[node as usize];
            let slot = index >> (3 * d) & 7;
            node = children[slot];
            children[slot] = if d == 0 {
                leaf
            } else {
                self.nodes.len() as u32 + 1
            };
            self.nodes.push(children);
        }
        PersistentArrayVersion(root)
    }
}

impl<T> FromIterator<T> for PersistentArray<T> {
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let values: Vec<_> = iter.into_iter().collect();
        let len = values.len();
        let mut nodes = Vec::new();
        let mut start = 0;
        let mut width = len;
        let mut depth = 0;
        while width > 1 {
            let next = nodes.len();
            for i in (0..width).step_by(8) {
                nodes.push(std::array::from_fn(|j| (start + i + j) as u32));
            }
            start = next;
            width = width.div_ceil(8);
            depth += 1;
        }
        Self {
            len,
            depth,
            base: PersistentArrayVersion(start as u32),
            nodes,
            values,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PersistentArray;
    use crate::tools::Xorshift;

    #[test]
    fn test_persistent_array() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 7, 8, 9, 63, 64, 65, 511, 512, 513, 4097] {
            let values: Vec<_> = (0..n as u64).collect();
            for (mut a, initial) in [
                (PersistentArray::new(n, u64::MAX), vec![u64::MAX; n]),
                (values.iter().copied().collect(), values),
            ] {
                assert_eq!(a.len(), n);
                assert_eq!(a.is_empty(), n == 0);
                let mut versions = vec![(a.base(), initial)];
                if n != 0 {
                    for step in 0..512 {
                        let parent = match step % 4 {
                            0 => 0,
                            1 => step,
                            _ => rng.random(0..=step),
                        };
                        let index = match step % 3 {
                            0 => 0,
                            1 => n - 1,
                            _ => rng.random(0..n),
                        };
                        let (version, values) = &versions[parent];
                        let mut expected = values.clone();
                        expected[index] = rng.rand64();
                        let next = a.set(*version, index, expected[index]);
                        versions.push((next, expected));
                    }
                }
                for (version, values) in versions {
                    for (index, expected) in values.iter().enumerate() {
                        assert_eq!(a.get(version, index), expected);
                    }
                }
            }
        }
    }
}
