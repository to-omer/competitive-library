#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub struct PersistentStackVersion(usize);

/// A stack whose pushes and pops return new versions.
#[derive(Clone, Debug)]
pub struct PersistentStack<T> {
    nodes: Vec<(T, PersistentStackVersion, usize)>,
}

impl<T> Default for PersistentStack<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> PersistentStack<T> {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            nodes: Vec::with_capacity(capacity),
        }
    }

    pub fn base(&self) -> PersistentStackVersion {
        PersistentStackVersion(0)
    }

    pub fn len(&self, version: PersistentStackVersion) -> usize {
        if self.is_empty(version) {
            0
        } else {
            self.nodes[version.0 - 1].2
        }
    }

    pub fn is_empty(&self, version: PersistentStackVersion) -> bool {
        version == self.base()
    }

    pub fn push(&mut self, version: PersistentStackVersion, value: T) -> PersistentStackVersion {
        self.nodes.push((value, version, self.len(version) + 1));
        PersistentStackVersion(self.nodes.len())
    }

    pub fn peek(&self, version: PersistentStackVersion) -> Option<&T> {
        self.pop(version).map(|(value, _)| value)
    }

    pub fn pop(&self, version: PersistentStackVersion) -> Option<(&T, PersistentStackVersion)> {
        let (value, prev, _) = &self.nodes[version.0.checked_sub(1)?];
        Some((value, *prev))
    }
}

#[cfg(test)]
mod tests {
    use super::PersistentStack;
    use crate::tools::Xorshift;

    #[test]
    fn test_persistent_stack() {
        let mut rng = Xorshift::default();
        let mut stack = PersistentStack::new();
        let mut versions = vec![(stack.base(), Vec::new())];
        for i in 0..4096 {
            let parent = if i < 512 { i } else { rng.random(0..=i) };
            let (v, a) = &versions[parent];
            let mut expected = a.clone();
            let x = [0, u64::MAX, rng.rand64()][i % 3];
            expected.push(x);
            versions.push((stack.push(*v, x), expected));
        }
        for (mut v, mut expected) in versions {
            loop {
                assert_eq!(stack.len(v), expected.len());
                assert_eq!(stack.is_empty(v), expected.is_empty());
                assert_eq!(stack.peek(v), expected.last());
                let Some(x) = expected.pop() else {
                    assert_eq!(stack.pop(v), None);
                    break;
                };
                let (&value, prev) = stack.pop(v).unwrap();
                assert_eq!(value, x);
                v = prev;
            }
        }
    }
}
