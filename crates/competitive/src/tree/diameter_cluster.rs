use super::{Cluster, Zero};
use std::ops::Add;

/// Diameter under edge updates, including negative weights and zero-edge paths.
/// Build with `tree.static_top_tree().dp::<DiameterCluster<_>>(0..n, weights)`.
/// Read `fold_all()` after each `set_edge`. For fixed nonnegative weights use `diameter`.
#[derive(Clone, Copy, Debug)]
pub struct DiameterCluster<T> {
    pub length: T,
    endpoints: [u32; 2],
    span: T,
    top: T,
    bottom: T,
    from_top: u32,
    from_bottom: u32,
}

impl<T> DiameterCluster<T> {
    pub fn endpoints(&self) -> [usize; 2] {
        self.endpoints.map(|v| v as usize)
    }
}

impl<T> Cluster for DiameterCluster<T>
where
    T: Clone + Ord + Zero + Add<Output = T>,
{
    type Vertex = usize;
    type Edge = T;

    fn vertex(&v: &usize, edge: Option<&T>, _: usize, _: usize) -> Self {
        let span = edge.cloned().unwrap_or_else(T::zero);
        Self {
            length: T::zero(),
            endpoints: [v as u32; 2],
            top: span.clone(),
            bottom: T::zero(),
            from_top: v as u32,
            from_bottom: v as u32,
            span,
        }
    }

    #[inline]
    fn compress(a: &Self, b: &Self) -> Self {
        fn longer<T, I>(s: &T, i: I, t: &T, j: I) -> (T, I)
        where
            T: Ord + Clone,
            I: Ord,
        {
            if s == t {
                (s.clone(), i.max(j))
            } else if s > t {
                (s.clone(), i)
            } else {
                (t.clone(), j)
            }
        }
        let (x, y) = (a.from_bottom, b.from_top);
        let cross = a.bottom.clone() + b.top.clone();
        let (length, endpoints) = longer(&a.length, a.endpoints, &b.length, b.endpoints);
        let (length, endpoints) = longer(&length, endpoints, &cross, [x.min(y), x.max(y)]);
        let (top, from_top) = longer(&a.top, a.from_top, &(a.span.clone() + b.top.clone()), y);
        let (bottom, from_bottom) = longer(
            &b.bottom,
            b.from_bottom,
            &(b.span.clone() + a.bottom.clone()),
            x,
        );
        Self {
            length,
            endpoints,
            span: a.span.clone() + b.span.clone(),
            top,
            bottom,
            from_top,
            from_bottom,
        }
    }

    fn close(mut path: Self) -> Self {
        path.span = T::zero();
        path.bottom = path.top.clone();
        path.from_bottom = path.from_top;
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        graph::Graph,
        tools::{Xorshift, testutil::for_each_tree},
    };

    #[test]
    fn diameter_cluster() {
        let mut rng = Xorshift::default();
        for_each_tree(40, |g| {
            let n = g.vertices_size();
            let tree = g.rooted_tree(rng.random(0..n));
            let mut weights = vec![-1i64; n - 1];
            let mut dp = tree
                .static_top_tree()
                .dp::<DiameterCluster<_>>(0..n, weights.iter().copied());
            for i in 0..=2 * (n - 1) {
                if i != 0 {
                    let e = (i - 1) % (n - 1);
                    weights[e] = if i < n { 0 } else { rng.random(-4..=8) };
                    dp.set_edge(e, weights[e]);
                }
                let mut best = (0, [0; 2]);
                for a in 0..n {
                    let mut stack = vec![(a, !0, 0)];
                    while let Some((b, p, d)) = stack.pop() {
                        best = best.max((d, [a.min(b), a.max(b)]));
                        for e in g.neighbors(b) {
                            if e.to != p {
                                stack.push((e.to, b, d + weights[e.label]));
                            }
                        }
                    }
                }
                let result = dp.fold_all();
                assert_eq!((result.length, result.endpoints()), best);
            }
        });
    }
}
