use std::mem::swap;

/// Time zero is the initial partition. Every call to `unite` advances time by one.
/// Query any past time in `0..=self.time()`. Use `PersistentUnionFind` to branch from it.
#[derive(Clone, Debug)]
pub struct PartiallyPersistentUnionFind {
    time: usize,
    // Time of attachment and parent index, or MAX and the negated size for a root.
    cells: Vec<(usize, isize)>,
    sizes: Vec<Vec<(usize, usize)>>,
}

impl PartiallyPersistentUnionFind {
    pub fn new(n: usize) -> Self {
        Self {
            time: 0,
            cells: vec![(usize::MAX, -1); n],
            sizes: vec![Vec::new(); n],
        }
    }

    pub fn time(&self) -> usize {
        self.time
    }

    pub fn find_root(&self, time: usize, mut x: usize) -> usize {
        while self.cells[x].0 <= time {
            x = self.cells[x].1 as usize;
        }
        x
    }

    pub fn same(&self, time: usize, x: usize, y: usize) -> bool {
        self.find_root(time, x) == self.find_root(time, y)
    }

    pub fn size(&self, time: usize, x: usize) -> usize {
        let history = &self.sizes[self.find_root(time, x)];
        let i = history.partition_point(|&(t, _)| t <= time);
        if i == 0 { 1 } else { history[i - 1].1 }
    }

    pub fn unite(&mut self, x: usize, y: usize) -> bool {
        let mut a = self.find_root(self.time, x);
        let mut b = self.find_root(self.time, y);
        self.time += 1;
        if a == b {
            return false;
        }
        if self.cells[a].1 > self.cells[b].1 {
            swap(&mut a, &mut b);
        }
        self.cells[a].1 += self.cells[b].1;
        self.cells[b] = (self.time, a as isize);
        self.sizes[a].push((self.time, self.cells[a].1.unsigned_abs()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_partially_persistent_union_find() {
        let mut rng = Xorshift::default();
        for n in [0, 1, 2, 3, 8, 31, 64, 127] {
            let mut uf = PartiallyPersistentUnionFind::new(n);
            let mut history: Vec<Vec<_>> = vec![(0..n).collect()];
            for i in 0..4 * n {
                let x = rng.random(0..n);
                let y = if i % 3 == 0 { x } else { rng.random(0..n) };
                let mut labels = history[i].clone();
                let (a, b) = (labels[x], labels[y]);
                assert_eq!(uf.unite(x, y), a != b);
                for id in &mut labels {
                    if *id == b {
                        *id = a;
                    }
                }
                history.push(labels);
            }
            assert_eq!(uf.time(), history.len() - 1);
            for (t, labels) in history.iter().enumerate() {
                for x in 0..n {
                    let root = uf.find_root(t, x);
                    assert_eq!(labels[root], labels[x]);
                    assert_eq!(uf.find_root(t, root), root);
                    let mut size = 0;
                    for y in 0..n {
                        let same = labels[x] == labels[y];
                        assert_eq!(uf.same(t, x, y), same);
                        size += usize::from(same);
                    }
                    assert_eq!(uf.size(t, x), size);
                }
            }
        }
    }
}
