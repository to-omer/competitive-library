use super::{RootedTree, previous_occurrences};
use std::hash::Hash;

impl<E> RootedTree<E> {
    /// Number of distinct values in each subtree, indexed by vertex.
    pub fn subtree_count_distinct<T>(&self, values: &[T]) -> Vec<u32>
    where
        T: Eq + Hash,
    {
        let n = self.vertices_size();
        if n <= u32::BITS as usize {
            let mut masks: Vec<u32> = values[..n]
                .iter()
                .map(|x| 1 << values.iter().position(|y| x == y).unwrap())
                .collect();
            for (v, p) in self.bottom_up() {
                masks[p] |= masks[v];
            }
            masks.iter_mut().for_each(|x| *x = x.count_ones());
            return masks;
        }
        let mut size: Vec<u32> = self.subtree_sizes();
        let mut index = vec![0u32; n];
        let mut parent = vec![0u32; n];
        let mut ordered = vec![&values[self.root()]; n];
        for (v, p) in self.bottom_up().rev() {
            size[p] -= size[v];
            let i = index[p] + size[p];
            index[v] = i;
            parent[i as usize] = index[p];
            ordered[i as usize] = &values[v];
        }

        // A closed subtree points to its nearest open ancestor. Subtracting one
        // at each consecutive pair's LCA leaves one contribution per distinct value.
        let mut links = size;
        for (i, v) in links.iter_mut().enumerate() {
            *v = i as u32;
        }
        let mut count = vec![1u32; n];
        for (i, prev) in previous_occurrences(&ordered).enumerate().skip(1) {
            let mut v = i - 1;
            while v > parent[i] as usize {
                links[v] = parent[v];
                v = parent[v] as usize;
            }
            if let Some(mut j) = prev {
                while links[j] as usize != j {
                    links[j] = links[links[j] as usize];
                    j = links[j] as usize;
                }
                count[j] = count[j].wrapping_sub(1);
            }
        }
        for i in (1..n).rev() {
            let p = parent[i] as usize;
            count[p] = count[p].wrapping_add(count[i]);
        }
        for i in &mut index {
            *i = count[*i as usize];
        }
        index
    }
}

#[cfg(test)]
mod tests {
    use crate::tools::{
        Xorshift,
        testutil::{for_each_subtree, for_each_tree},
    };

    #[test]
    fn subtree_count_distinct() {
        let mut rng = Xorshift::default();
        for_each_tree(60, |g| {
            let n = g.vertices_size();
            for values in [
                vec![0; n],
                (0..n).collect(),
                (0..n).map(|_| rng.random(0..5usize)).collect(),
            ] {
                let mut counts = Vec::new();
                for_each_subtree(g, |root, v, sub, _| {
                    if v == 0 {
                        counts = g.rooted_tree(root).subtree_count_distinct(&values);
                    }
                    let mut distinct: Vec<_> = sub.iter().map(|&u| values[u]).collect();
                    distinct.sort_unstable();
                    distinct.dedup();
                    assert_eq!(counts[v] as usize, distinct.len());
                });
            }
        });
    }
}
