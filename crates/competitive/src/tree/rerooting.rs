use super::{AbelianMonoid, RootedTree, TreeEdge};

/// All roots and both components of every cut, indexed by the child in the original tree.
#[derive(Clone, Debug)]
pub struct ReRooting<T> {
    index: Vec<u32>,
    values: Vec<T>,
    sides: Vec<[T; 2]>,
}

impl<E> RootedTree<E>
where
    E: TreeEdge,
{
    /// At every root, `vertex(aggregate, vertex_id)` adds the vertex to the combined
    /// contributions. `edge(value, from, to, edge_id)` transports the result across an edge.
    /// Use `reroot_with_sides` to retain the values before transport on both sides.
    pub fn reroot<M>(
        &self,
        vertex: impl Fn(&M::T, usize) -> M::T,
        edge: impl Fn(&M::T, usize, usize, E::Id) -> M::T,
    ) -> Vec<M::T>
    where
        M: AbelianMonoid,
    {
        let mut acc = vec![M::unit(); self.vertices_size()];
        let mut children = Vec::with_capacity(self.edges_size());
        for (v, p, e) in self.bottom_up_edges() {
            let x = edge(&vertex(&acc[v], v), v, p, e);
            let sum = M::operate(&acc[p], &x);
            // The finished child's slot holds the fold of its earlier siblings.
            acc[v] = std::mem::replace(&mut acc[p], sum);
            children.push(x);
        }
        acc[self.root()] = M::unit();
        for ((v, p, e), x) in self.bottom_up_edges().zip(children).rev() {
            let up = vertex(&M::operate(&acc[v], &acc[p]), p);
            M::operate_assign(&mut acc[p], &x);
            acc[v] = edge(&up, p, v, e);
        }
        for (v, value) in acc.iter_mut().enumerate() {
            *value = vertex(value, v);
        }
        acc
    }

    /// Like `reroot`, also storing the two rooted trees obtained by cutting each edge.
    /// The child-to-parent transfer is evaluated twice and must give the same result.
    /// For (distance sum, count) under any root, use
    /// `tree.reroot_with_sides::<(AdditiveOperation<i64>, AdditiveOperation<i64>)>(
    /// |&(s,n),_| (s,n+1), |&(s,n),_,_,_| (s+n,n)).subtree(&hld, v, root)`.
    pub fn reroot_with_sides<M>(
        &self,
        vertex: impl Fn(&M::T, usize) -> M::T,
        edge: impl Fn(&M::T, usize, usize, E::Id) -> M::T,
    ) -> ReRooting<M::T>
    where
        M: AbelianMonoid,
    {
        let n = self.vertices_size();
        // Store the large values in traversal order. Each parent has already
        // been assigned its position when walking the edges in reverse.
        let mut index = vec![0u32; n];
        index[self.root()] = (n - 1) as u32;
        let mut parents = vec![0u32; n - 1];
        for (i, (v, p)) in self.bottom_up().enumerate().rev() {
            index[v] = i as u32;
            parents[i] = index[p];
        }
        let mut values = vec![M::unit(); n];
        let mut sides = Vec::with_capacity(n - 1);
        for (i, (v, p, e)) in self.bottom_up_edges().enumerate() {
            let j = parents[i] as usize;
            let child = vertex(&values[i], v);
            let sum = M::operate(&values[j], &edge(&child, v, p, e));
            values[i] = std::mem::replace(&mut values[j], sum);
            sides.push([child, M::unit()]);
        }
        values[n - 1] = M::unit();
        for (i, (v, p, e)) in self.bottom_up_edges().enumerate().rev() {
            let j = parents[i] as usize;
            let parent = vertex(&M::operate(&values[i], &values[j]), p);
            let child = edge(&sides[i][0], v, p, e);
            M::operate_assign(&mut values[j], &child);
            values[i] = edge(&parent, p, v, e);
            sides[i][1] = parent;
        }
        let vertices = self.bottom_up().map(|(v, _)| v).chain([self.root()]);
        for (x, v) in values.iter_mut().zip(vertices) {
            *x = vertex(x, v);
        }
        ReRooting {
            index,
            values,
            sides,
        }
    }
}

impl<T> ReRooting<T> {
    pub fn all(&self, root: usize) -> &T {
        &self.values[self.index[root] as usize]
    }

    /// For a non-root child, returns the child side and the parent side, each rooted at its endpoint.
    pub fn sides(&self, child: usize) -> (&T, &T) {
        let [down, up] = &self.sides[self.index[child] as usize];
        (down, up)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        algebra::{AdditiveOperation, MaxOperation},
        graph::Graph,
        tools::{
            Xorshift,
            testutil::{for_each_subtree, for_each_tree},
        },
    };

    #[test]
    fn reroot() {
        let mut rng = Xorshift::default();
        for_each_tree(240, |g| {
            let n = g.vertices_size();
            let tree = g.rooted_tree(rng.random(0..n));
            let far = tree.reroot::<MaxOperation<u64>>(
                |&x, v| x + v as u64,
                |&x, v, p, e| x + e as u64 + u64::from(v > p),
            );
            for (root, d) in far.into_iter().enumerate() {
                let mut expected = 0;
                let mut stack = vec![(root, !0, root as u64)];
                while let Some((v, p, x)) = stack.pop() {
                    expected = expected.max(x);
                    for a in g.neighbors(v) {
                        if a.to != p {
                            stack.push((
                                a.to,
                                v,
                                x + a.to as u64 + a.label as u64 + u64::from(a.to > v),
                            ));
                        }
                    }
                }
                assert_eq!(d, expected);
            }
        });
    }

    #[test]
    fn reroot_subtrees() {
        let mut rng = Xorshift::default();
        for_each_tree(48, |g| {
            let n = g.vertices_size();
            let tree = g.rooted_tree(rng.random(0..n));
            let hld = tree.hld();
            let cost = |from: usize, to: usize, e: usize| (2 * from + to + e % 5) as i64;
            let vertex = |&(s, n): &(i64, i64), v: usize| (s + v as i64, n + 1);
            let edge = |&(s, n): &(i64, i64), from, to, e| (s + cost(from, to, e) * n, n);
            type Sum = (AdditiveOperation<i64>, AdditiveOperation<i64>);
            let all = tree.reroot::<Sum>(vertex, edge);
            let sums = tree.reroot_with_sides::<Sum>(vertex, edge);
            let mut distance = vec![vec![0; n]; n];
            let mut parent = vec![vec![!0; n]; n];
            for root in 0..n {
                let mut order = vec![root];
                for i in 0..n {
                    let v = order[i];
                    for a in g.neighbors(v) {
                        if a.to != parent[root][v] {
                            parent[root][a.to] = v;
                            distance[root][a.to] = distance[root][v] + cost(a.to, v, a.label);
                            order.push(a.to);
                        }
                    }
                }
            }
            for_each_subtree(g, |root, v, sub, _| {
                let sum = sub.iter().map(|&u| distance[v][u] + u as i64).sum();
                let expected = (sum, sub.len() as i64);
                let p = parent[root][v];
                if p == !0 {
                    assert_eq!(all[v], expected);
                    assert_eq!(*sums.all(v), expected);
                } else if parent[tree.root()][v] == p {
                    assert_eq!(*sums.sides(v).0, expected);
                } else {
                    assert_eq!(*sums.sides(p).1, expected);
                }
                assert_eq!(*sums.subtree(&hld, v, root), expected);
            });
        });
    }
}
