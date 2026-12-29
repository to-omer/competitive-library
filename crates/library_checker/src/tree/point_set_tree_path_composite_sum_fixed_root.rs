use competitive::prelude::*;
use competitive::{
    num::{One, Zero, mint_basic::MInt998244353 as M},
    tree::{Cluster, RootedTree},
};

#[codesnip::entry("Dp", include("MInt", "StaticTopTree"))]
struct Dp {
    a: M,
    up: M,
}

#[codesnip::entry("Dp")]
impl Cluster for Dp {
    type Vertex = M;
    type Edge = (M, M);

    fn vertex(&v: &M, edge: Option<&Self::Edge>, size: usize, _: usize) -> Self {
        let (a, b) = edge.copied().unwrap_or((M::one(), M::zero()));
        // Each source on the far side of the edge contributes its intercept once.
        Self {
            a,
            up: a * v + b * M::new_unchecked(size as u32),
        }
    }

    fn compress(x: &Self, y: &Self) -> Self {
        Self {
            a: x.a * y.a,
            up: x.up + x.a * y.up,
        }
    }

    fn close(path: Self) -> Self {
        Self {
            a: M::one(),
            up: path.up,
        }
    }
}

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => SetVertex { v: BoundedInt<usize, 199_999>, x: M }
        1 => SetEdge { e: BoundedInt<usize, 199_998>, a: M, b: M }
    }
}

#[verify::library_checker(
    "point_set_tree_path_composite_sum_fixed_root",
    include("Dp", "Query"),
    huge_pages
)]
pub fn point_set_tree_path_composite_sum_fixed_root(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(
        n,
        q,
        values: [M; n],
        edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>, M, M); n - 1],
        queries: [Query; q],
    );
    let tree = RootedTree::from_indexed_edges(n, 0, edges.iter().map(|&(u, v, _, _)| (u, v)))
        .static_top_tree();
    let mut dp = tree.dp::<Dp>(values, edges.into_iter().map(|(_, _, a, b)| (a, b)));

    for query in queries {
        match query {
            Query::SetVertex { v, x } => dp.set_vertex(v, x),
            Query::SetEdge { e, a, b } => dp.set_edge(e, (a, b)),
        }
        pp!(dp.fold_all().up);
    }
}
