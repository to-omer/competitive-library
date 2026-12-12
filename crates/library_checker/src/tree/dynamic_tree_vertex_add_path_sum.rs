use competitive::prelude::*;
use competitive::{
    algebra::{AdditiveOperation, EmptyActLazy},
    tree::{PathLinkCutTree, TopTree, TopTreeSpec},
};

#[codesnip::entry("SumTopTree", include("TopTree"))]
struct SumTopTree;

#[codesnip::entry("SumTopTree")]
impl TopTreeSpec for SumTopTree {
    type Info = i64;
    type Point = i64;
    type Path = (i64, i64);

    fn vertex(info: &Self::Info) -> Self::Path {
        (*info, *info)
    }

    fn add_vertex(point: &Self::Point, info: &Self::Info) -> Self::Path {
        (*point + *info, *info)
    }

    fn add_edge(path: &Self::Path) -> Self::Point {
        path.0
    }

    fn rake(left: &Self::Point, right: &Self::Point) -> Self::Point {
        *left + *right
    }

    fn compress(left: &Self::Path, right: &Self::Path) -> Self::Path {
        (left.0 + right.0, left.1 + right.1)
    }

    fn reverse(_path: &mut Self::Path) {}
}

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 2> {
        0 => Relink { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999>, w: BoundedInt<usize, 199_999>, x: BoundedInt<usize, 199_999> }
        1 => Add { p: BoundedInt<usize, 199_999>, x: BoundedInt<i64, 1_000_000_000> }
        2 => Sum { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999> }
    }
}

#[verify::library_checker("dynamic_tree_vertex_add_path_sum", include("LinkCutTree", "Query"))]
pub fn dynamic_tree_vertex_add_path_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); n - 1]);
    let mut tree = PathLinkCutTree::<EmptyActLazy<AdditiveOperation<i64>>>::from_edges(a, &edges);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => {
                tree.cut(u, v);
                tree.link(w, x);
            }
            Query::Add { p, x } => tree.modify(p, |value| *value + x),
            Query::Sum { u, v } => {
                pp!(tree.fold_path(u, v));
            }
        }
    }
}

#[verify::library_checker("dynamic_tree_vertex_add_path_sum", include("Query", "SumTopTree"))]
pub fn dynamic_tree_vertex_add_path_sum_top_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); n - 1]);
    let mut tree = TopTree::<SumTopTree>::from_edges(a, &edges);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => {
                tree.cut(u, v);
                tree.link(w, x);
            }
            Query::Add { p, x } => tree.modify(p, |value| *value + x),
            Query::Sum { u, v } => {
                pp!(tree.fold_path(u, v).1);
            }
        }
    }
}
