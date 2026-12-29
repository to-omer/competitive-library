use super::{Associative, Commutative, Magma, Unital, Zero};

/// Diameter of a vertex set in a fixed tree with nonnegative edge weights.
/// Use the same distance function for all sets. As a monoid, the empty set is
/// `None` and a singleton is `Some(VertexSetDiameter::new(v, distance))`.
/// For edge updates on the entire tree use DiameterCluster.
#[derive(Clone, Copy)]
pub struct VertexSetDiameter<T, F> {
    pub length: T,
    endpoints: [u32; 2],
    distance: F,
}

impl<T, F> VertexSetDiameter<T, F> {
    pub fn new(v: usize, distance: F) -> Self
    where
        T: Zero,
        F: Fn(usize, usize) -> T,
    {
        Self {
            length: T::zero(),
            endpoints: [v as u32; 2],
            distance,
        }
    }

    pub fn endpoints(&self) -> [usize; 2] {
        self.endpoints.map(|v| v as usize)
    }

    pub fn merge(&self, other: &Self) -> Self
    where
        T: Clone + Ord,
        F: Clone + Fn(usize, usize) -> T,
    {
        let mut best = if (&self.length, self.endpoints) > (&other.length, other.endpoints) {
            self
        } else {
            other
        }
        .clone();
        for &a in self.distinct_endpoints() {
            for &b in other.distinct_endpoints() {
                let d = (self.distance)(a as usize, b as usize);
                let ends = [a.min(b), a.max(b)];
                if (&d, ends) > (&best.length, best.endpoints) {
                    best.length = d;
                    best.endpoints = ends;
                }
            }
        }
        best
    }

    fn distinct_endpoints(&self) -> &[u32] {
        &self.endpoints[..1 + usize::from(self.endpoints[0] != self.endpoints[1])]
    }
}

impl<T, F> Magma for VertexSetDiameter<T, F>
where
    T: Clone + Ord,
    F: Clone + Fn(usize, usize) -> T,
{
    type T = Option<Self>;
    fn operate(x: &Self::T, y: &Self::T) -> Self::T {
        match (x, y) {
            (Some(a), Some(b)) => Some(a.merge(b)),
            (None, z) | (z, None) => z.clone(),
        }
    }
}

impl<T, F> Associative for VertexSetDiameter<T, F>
where
    T: Clone + Ord,
    F: Clone + Fn(usize, usize) -> T,
{
}
impl<T, F> Commutative for VertexSetDiameter<T, F>
where
    T: Clone + Ord,
    F: Clone + Fn(usize, usize) -> T,
{
}
impl<T, F> Unital for VertexSetDiameter<T, F>
where
    T: Clone + Ord,
    F: Clone + Fn(usize, usize) -> T,
{
    fn unit() -> Self::T {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_structure::SegmentTree,
        graph::Graph,
        tools::{Xorshift, testutil::for_each_tree},
    };

    #[test]
    fn vertex_set_diameter() {
        let mut rng = Xorshift::default();
        for_each_tree(38, |g| {
            let n = g.vertices_size();
            let mut dist = vec![vec![0; n]; n];
            for (root, row) in dist.iter_mut().enumerate() {
                let mut stack = vec![(root, !0)];
                while let Some((v, p)) = stack.pop() {
                    for a in g.neighbors(v) {
                        if a.to != p {
                            row[a.to] = row[v] + a.label % 4;
                            stack.push((a.to, v));
                        }
                    }
                }
            }
            let d = |a: usize, b: usize| dist[a][b];
            let mut vertices: Vec<_> = (0..n).collect();
            rng.shuffle(&mut vertices);
            vertices.push(vertices[0]);
            let seg = SegmentTree::<VertexSetDiameter<_, _>>::from_vec(
                vertices
                    .iter()
                    .map(|&v| Some(VertexSetDiameter::new(v, d)))
                    .collect(),
            );
            let empty = seg.fold(0..0);
            assert!(VertexSetDiameter::operate(&empty, &empty).is_none());
            for l in 0..=vertices.len() {
                assert!(seg.fold(l..l).is_none());
                let mut expected = (0, [0; 2]);
                for r in l..vertices.len() {
                    let a = vertices[r];
                    for &b in &vertices[l..=r] {
                        expected = expected.max((d(a, b), [a.min(b), a.max(b)]));
                    }
                    let result = seg.fold(l..=r).unwrap();
                    assert_eq!((result.length, result.endpoints()), expected);
                }
            }
        });
    }
}
