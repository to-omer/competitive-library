use super::RootedTree;

impl<E> RootedTree<E> {
    /// Returns the number of distinct rooted subtrees and their zero-based classes
    /// by vertex, ignoring sibling order. Class IDs are local to this tree. O(n).
    pub fn subtree_classes(&self) -> (usize, Vec<u32>) {
        let n = self.vertices_size();
        let mut nodes = vec![(0u32, 0u32); n];
        let mut class = vec![0u32; n];
        let mut max_leaves = 0;
        for (v, p) in self.bottom_up() {
            let leaf = nodes[v].1 | class[v] == 0;
            nodes[v].0 = p as u32;
            nodes[p].1 += u32::from(!leaf);
            class[p] += u32::from(leaf);
            max_leaves = max_leaves.max(class[p]);
        }

        // The leaf count is the first prefix of the sorted child classes.
        let mut step = vec![(0u32, 0u32); max_leaves as usize + 1];
        let mut heads = vec![u32::MAX];
        for (v, ((_, left), id)) in nodes.iter_mut().zip(&mut class).enumerate() {
            if *left == 0 && *id != 0 {
                let end = &mut step[*id as usize].1;
                if *end == 0 {
                    *end = heads.len() as u32;
                    heads.push(u32::MAX);
                }
                *id = *end;
                *left = std::mem::replace(&mut heads[*id as usize], v as u32);
            }
        }
        let mut group = 1;
        while group < heads.len() && heads[group] as usize != self.root() {
            let mut v = heads[group];
            // An older transition appended a different child class.
            let prefix = step.len() as u32;
            let terminal = heads.len() as u32;
            while v != u32::MAX {
                let (p, next) = nodes[v as usize];
                let left = &mut nodes[p as usize].1;
                let id = &mut class[p as usize];
                let fresh = step.len() as u32;
                let (extend, finish) = &mut step[*id as usize];
                *left -= 1;
                if *left == 0 {
                    if *finish < terminal {
                        *finish = heads.len() as u32;
                        heads.push(u32::MAX);
                    }
                    *id = *finish;
                    *left = std::mem::replace(&mut heads[*id as usize], p);
                } else if *extend < prefix {
                    *extend = fresh;
                    *id = fresh;
                    step.push((0, 0));
                } else {
                    *id = *extend;
                }
                v = next;
            }
            group += 1;
        }
        (heads.len(), class)
    }

    /// The lexicographically smallest balanced parentheses over all sibling orders
    /// (false opens, true closes). Equal exactly for isomorphic rooted trees.
    /// O(n) time and space.
    pub fn canonical_form(&self) -> Vec<bool> {
        let n = self.vertices_size();
        let mut nodes = vec![Node::default(); n];
        let mut levels = vec![u32::MAX];
        for (v, p) in self.bottom_up().rev() {
            let d = nodes[p].offset + 1;
            if d as usize == levels.len() {
                levels.push(u32::MAX);
            }
            nodes[v].offset = d;
            nodes[v].parent = p as u32;
            nodes[v].next = std::mem::replace(&mut levels[d as usize], v as u32);
        }

        let mut groups = vec![Prefix::EMPTY];
        let mut parents = Vec::new();
        for &head in levels[1..].iter().rev() {
            let mut v = head;
            while v != u32::MAX {
                let node = &mut nodes[v as usize];
                let next = node.next;
                node.next = std::mem::replace(&mut groups[node.prefix as usize].head, v);
                v = next;
            }
            parents.clear();
            parents.push(Prefix::EMPTY);
            // Reversed preorder visits smaller child sequences first and puts a
            // sequence after its extensions, as closing is larger than opening.
            let mut group = u32::MAX;
            let mut rest = 0;
            while rest != u32::MAX {
                let next = std::mem::replace(&mut groups[rest as usize].next, group);
                group = std::mem::replace(&mut rest, next);
            }
            while group != u32::MAX {
                let first = parents.len() as u32;
                let mut v = groups[group as usize].head;
                while v != u32::MAX {
                    let child = nodes[v as usize];
                    let parent = &mut nodes[child.parent as usize];
                    let fresh = parents.len() as u32;
                    let prefix = &mut parents[parent.prefix as usize];
                    if prefix.child < first {
                        // Insert immediately after the prefix. This keeps the trie
                        // in preorder with branches in reverse child-class order.
                        prefix.child = fresh;
                        let next = std::mem::replace(&mut prefix.next, fresh);
                        parents.push(Prefix {
                            next,
                            ..Prefix::EMPTY
                        });
                        parent.prefix = fresh;
                    } else {
                        parent.prefix = prefix.child;
                    }
                    let offset = parent.size + 1;
                    parent.size += child.size + 2;
                    nodes[v as usize].offset = offset;
                    v = child.next;
                }
                group = groups[group as usize].next;
            }
            std::mem::swap(&mut groups, &mut parents);
        }
        let mut form = vec![true; 2 * n];
        form[0] = false;
        for (v, p) in self.bottom_up().rev() {
            nodes[v].offset += nodes[p].offset;
            form[nodes[v].offset as usize] = false;
        }
        form
    }
}

#[derive(Clone, Copy, Default)]
struct Node {
    parent: u32,
    next: u32,
    prefix: u32,
    size: u32,
    offset: u32,
}

struct Prefix {
    head: u32,
    next: u32,
    child: u32,
}

impl Prefix {
    const EMPTY: Self = Self {
        head: u32::MAX,
        next: u32::MAX,
        child: 0,
    };
}

#[cfg(test)]
mod tests {
    use crate::{
        graph::{Graph, UndirectedSparseGraph},
        tools::testutil::for_each_tree,
    };
    use std::collections::HashMap;

    fn encode(g: &UndirectedSparseGraph, v: usize, p: usize, forms: &mut [Vec<bool>]) {
        let mut children = Vec::new();
        for a in g.neighbors(v) {
            if a.to != p {
                encode(g, a.to, v, forms);
                children.push(a.to);
            }
        }
        children.sort_unstable_by_key(|&u| &forms[u]);
        let mut form = vec![false];
        for u in children {
            form.extend(&forms[u]);
        }
        form.push(true);
        forms[v] = form;
    }

    #[test]
    fn subtree_classes() {
        for_each_tree(120, |g| {
            let n = g.vertices_size();
            for root in 0..n {
                let mut forms = vec![vec![]; n];
                encode(g, root, n, &mut forms);
                let (count, classes) = g.rooted_tree(root).subtree_classes();
                let mut ids = HashMap::new();
                let mut seen = vec![false; count];
                for (v, form) in forms.iter().enumerate() {
                    let id = classes[v];
                    assert_eq!(*ids.entry(form).or_insert(id), id);
                    seen[id as usize] = true;
                }
                assert_eq!(count, ids.len());
                assert!(seen.into_iter().all(|x| x));
            }
        });
    }

    #[test]
    fn canonical_form() {
        for_each_tree(120, |g| {
            let n = g.vertices_size();
            for root in 0..n {
                let mut forms = vec![vec![]; n];
                encode(g, root, n, &mut forms);
                assert_eq!(g.rooted_tree(root).canonical_form(), forms[root]);
            }
        });
    }
}
