use super::{Associative, Commutative, Magma, ReRooting, RootedTree, TreeEdge, Unital, Zero};
use std::ops::Add;

/// Diameter and a longest path from the root of a subtree.
#[derive(Clone, Copy, Debug)]
pub struct SubtreeDiameter<T> {
    pub length: T,
    endpoints: [u32; 2],
    pub height: T,
    farthest: u32,
}

impl<T> SubtreeDiameter<T> {
    pub fn endpoints(&self) -> [usize; 2] {
        self.endpoints.map(|v| v as usize)
    }

    pub fn farthest(&self) -> usize {
        self.farthest as usize
    }
}

impl<E> RootedTree<E>
where
    E: TreeEdge,
{
    /// Diameters for every root and both sides of every edge, with nonnegative weights.
    /// For a single diameter and its entire path use `diameter`.
    pub fn subtree_diameters<T>(&self, weight: impl Fn(E::Id) -> T) -> ReRooting<SubtreeDiameter<T>>
    where
        T: Clone + Ord + Zero + Add<Output = T>,
    {
        self.reroot_with_sides::<DiameterMerge<T>>(
            |x, v| {
                if x.farthest == !0 {
                    SubtreeDiameter {
                        length: T::zero(),
                        endpoints: [v as u32; 2],
                        height: T::zero(),
                        farthest: v as u32,
                    }
                } else {
                    x.clone()
                }
            },
            |x, _, to, e| {
                let mut y = x.clone();
                y.height = y.height + weight(e);
                y.extend(y.height.clone(), y.farthest, to as u32);
                y
            },
        )
    }
}

impl<T> SubtreeDiameter<T>
where
    T: Ord,
{
    fn extend(&mut self, length: T, a: u32, b: u32) {
        let ends = [a.min(b), a.max(b)];
        if (&length, ends) > (&self.length, self.endpoints) {
            self.length = length;
            self.endpoints = ends;
        }
    }
}

struct DiameterMerge<T>(std::marker::PhantomData<T>);
impl<T> Magma for DiameterMerge<T>
where
    T: Clone + Ord + Add<Output = T>,
{
    type T = SubtreeDiameter<T>;
    fn operate(a: &Self::T, b: &Self::T) -> Self::T {
        if a.farthest == !0 {
            return b.clone();
        }
        if b.farthest == !0 {
            return a.clone();
        }
        let mut result = if (&a.length, a.endpoints) > (&b.length, b.endpoints) {
            a
        } else {
            b
        }
        .clone();
        result.extend(a.height.clone() + b.height.clone(), a.farthest, b.farthest);
        let far = if (&a.height, a.farthest) > (&b.height, b.farthest) {
            a
        } else {
            b
        };
        result.height = far.height.clone();
        result.farthest = far.farthest;
        result
    }
}
impl<T> Associative for DiameterMerge<T> where T: Clone + Ord + Add<Output = T> {}
impl<T> Commutative for DiameterMerge<T> where T: Clone + Ord + Add<Output = T> {}
impl<T> Unital for DiameterMerge<T>
where
    T: Clone + Ord + Zero + Add<Output = T>,
{
    fn unit() -> Self::T {
        SubtreeDiameter {
            length: T::zero(),
            endpoints: [!0; 2],
            height: T::zero(),
            farthest: !0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        graph::Graph,
        tools::{
            Xorshift,
            testutil::{for_each_subtree, for_each_tree},
        },
    };

    #[test]
    fn subtree_diameters() {
        let mut rng = Xorshift::default();
        for_each_tree(48, |g| {
            let n = g.vertices_size();
            let tree = g.rooted_tree(rng.random(0..n));
            let hld = tree.hld();
            let w = |e: usize| (e % 5) as i64;
            let diam = tree.subtree_diameters(w);
            let mut dist = vec![vec![0; n]; n];
            for (root, row) in dist.iter_mut().enumerate() {
                let mut stack = vec![(root, !0)];
                while let Some((v, p)) = stack.pop() {
                    for a in g.neighbors(v) {
                        if a.to != p {
                            row[a.to] = row[v] + w(a.label);
                            stack.push((a.to, v));
                        }
                    }
                }
            }

            for_each_subtree(g, |root, v, sub, _| {
                let d = diam.subtree(&hld, v, root);
                let [x, y] = d.endpoints();
                assert!(sub.contains(&x) && sub.contains(&y));
                assert_eq!(d.length, dist[x][y]);
                assert_eq!(
                    d.length,
                    sub.iter()
                        .flat_map(|&a| sub.iter().map(move |&b| (a, b)))
                        .map(|(a, b)| dist[a][b])
                        .max()
                        .unwrap()
                );
                assert_eq!(d.height, sub.iter().map(|&u| dist[v][u]).max().unwrap());
                assert!(sub.contains(&d.farthest()));
                assert_eq!(d.height, dist[v][d.farthest()]);
            });
        });
    }

    #[test]
    fn diameter_merge_ties() {
        for height in 0..=3 {
            for length in height..=2 * height {
                let arm = |v| SubtreeDiameter {
                    length,
                    endpoints: [v, v + 1],
                    height,
                    farthest: v,
                };
                let (a, b, c) = (arm(1), arm(3), arm(5));
                let merge = DiameterMerge::operate;
                let fields = |x: SubtreeDiameter<_>| (x.length, x.endpoints, x.height, x.farthest);
                assert_eq!(fields(merge(&a, &b)), fields(merge(&b, &a)));
                assert_eq!(
                    fields(merge(&merge(&a, &b), &c)),
                    fields(merge(&a, &merge(&b, &c)))
                );
            }
        }
    }
}
