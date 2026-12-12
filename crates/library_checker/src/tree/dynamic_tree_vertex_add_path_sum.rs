use competitive::prelude::*;
use competitive::{
    algebra::{AdditiveOperation, EmptyActLazy},
    tree::{OfflineDynamicTreePathFold, PathFoldLinkCutTree, TopTree, TopTreeSpec},
};

#[codesnip::entry("SumTopTree", include("TopTree"))]
struct SumTopTree;

#[codesnip::entry("SumTopTree")]
impl TopTreeSpec for SumTopTree {
    type Info = i64;
    type Point = ();
    type Path = i64;

    fn vertex(info: &Self::Info) -> Self::Path {
        *info
    }

    fn add_vertex(_point: &Self::Point, info: &Self::Info) -> Self::Path {
        Self::vertex(info)
    }

    fn add_edge(_path: &Self::Path) -> Self::Point {}

    fn rake(_left: &Self::Point, _right: &Self::Point) -> Self::Point {}

    fn compress(left: &Self::Path, right: &Self::Path) -> Self::Path {
        *left + *right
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

#[verify::library_checker(
    "dynamic_tree_vertex_add_path_sum",
    include("LinkCutTree", "Query"),
    huge_pages
)]
pub fn dynamic_tree_vertex_add_path_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); n - 1]);
    let mut tree =
        PathFoldLinkCutTree::<EmptyActLazy<AdditiveOperation<i64>>>::from_edges(a, &edges);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => tree.relink(u, v, w, x),
            Query::Add { p, x } => tree.modify(p, |value| *value + x),
            Query::Sum { u, v } => {
                pp!(tree.fold_path(u, v));
            }
        }
    }
}

#[verify::library_checker(
    "dynamic_tree_vertex_add_path_sum",
    include("Query", "SumTopTree"),
    huge_pages
)]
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
                pp!(tree.fold_path(u, v));
            }
        }
    }
}

#[verify::library_checker(
    "dynamic_tree_vertex_add_path_sum",
    include("OfflineDynamicTreePathFold", "Query"),
    huge_pages
)]
pub fn dynamic_tree_vertex_add_path_sum_offline(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, mut a: [BoundedInt<i64, 1_000_000_000>; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); iter n - 1]);
    let mut tree = OfflineDynamicTreePathFold::<EmptyActLazy<AdditiveOperation<i64>>>::from_edges(
        a.iter().copied(),
        edges,
    );
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => tree.relink(u, v, w, x),
            Query::Add { p, x } => {
                a[p] += x;
                tree.set(p, a[p]);
            }
            Query::Sum { u, v } => tree.push_fold_path(u, v),
        }
    }
    for sum in tree.solve() {
        pp!(sum);
    }
}
