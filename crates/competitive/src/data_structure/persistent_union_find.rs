use super::{PersistentArray, PersistentArrayVersion};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use]
pub struct PersistentUnionFindVersion(PersistentArrayVersion);

/// Union by size with branching from any version. Each union or query takes O(log² n) time.
#[derive(Clone, Debug)]
pub struct PersistentUnionFind {
    cells: PersistentArray<isize>,
}

impl PersistentUnionFind {
    pub fn new(n: usize) -> Self {
        Self {
            cells: PersistentArray::new(n, -1),
        }
    }

    pub fn base(&self) -> PersistentUnionFindVersion {
        PersistentUnionFindVersion(self.cells.base())
    }

    pub fn find_root(&self, version: PersistentUnionFindVersion, x: usize) -> usize {
        self.find(version, x).0
    }

    pub fn same(&self, version: PersistentUnionFindVersion, x: usize, y: usize) -> bool {
        self.find_root(version, x) == self.find_root(version, y)
    }

    pub fn size(&self, version: PersistentUnionFindVersion, x: usize) -> usize {
        self.find(version, x).1
    }

    /// Returns `version` itself if `x` and `y` are already connected.
    pub fn unite(
        &mut self,
        version: PersistentUnionFindVersion,
        x: usize,
        y: usize,
    ) -> PersistentUnionFindVersion {
        let mut a = self.find(version, x);
        let mut b = self.find(version, y);
        if a.0 == b.0 {
            return version;
        }
        if a.1 < b.1 {
            std::mem::swap(&mut a, &mut b);
        }
        let root = self.cells.set(version.0, b.0, a.0 as isize);
        PersistentUnionFindVersion(self.cells.set(root, a.0, -((a.1 + b.1) as isize)))
    }

    fn find(&self, version: PersistentUnionFindVersion, mut x: usize) -> (usize, usize) {
        loop {
            let parent = *self.cells.get(version.0, x);
            if parent < 0 {
                return (x, parent.unsigned_abs());
            }
            x = parent as usize;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PersistentUnionFind;
    use crate::tools::Xorshift;

    #[test]
    fn test_persistent_union_find() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 8, 9, 64, 65] {
            let mut uf = PersistentUnionFind::new(n);
            let mut versions: Vec<(_, Vec<_>)> = vec![(uf.base(), (0..n).collect())];
            for i in 0..n * 8 {
                let parent = if i < n * 2 { i } else { rng.random(0..=i) };
                let (v, labels) = &versions[parent];
                let x = rng.random(0..n);
                let y = if i % 4 == 0 { x } else { rng.random(0..n) };
                let next = uf.unite(*v, x, y);
                if labels[x] == labels[y] {
                    assert_eq!(next, *v);
                }
                let mut merged = labels.clone();
                for id in &mut merged {
                    if *id == labels[y] {
                        *id = labels[x];
                    }
                }
                versions.push((next, merged));
            }
            for (v, labels) in versions {
                for x in 0..n {
                    let root = uf.find_root(v, x);
                    assert_eq!(labels[root], labels[x]);
                    assert_eq!(uf.find_root(v, root), root);
                    let mut size = 0;
                    for y in 0..n {
                        let same = labels[x] == labels[y];
                        assert_eq!(uf.same(v, x, y), same);
                        size += usize::from(same);
                    }
                    assert_eq!(uf.size(v, x), size);
                }
            }
        }
    }
}
