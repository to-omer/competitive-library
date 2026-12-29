use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation,
    data_structure::{DaryPrefixSumTreeU64, SegmentTree},
    tree::RootedTree,
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { u: BoundedInt<usize, 499_999>, x: BoundedInt<u64, 1_000_000_000> }
        1 => Sum { u: BoundedInt<usize, 499_999> }
    }
}

#[verify::library_checker(
    "vertex_add_subtree_sum",
    include("DaryPrefixSumTree", "Query", "RootedTree")
)]
pub fn vertex_add_subtree_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u64, 1_000_000_000>; n], p: [BoundedInt<usize, 499_998>; iter n - 1]);
    let tree = RootedTree::from_ordered_parents(p).dfs_preorder();
    let b: Vec<_> = tree.dfs_order().iter().map(|&v| a[v]).collect();
    let mut seg = DaryPrefixSumTreeU64::from_slice(&b);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { u, x } => seg.update(tree.dfs_index(u), x),
            Query::Sum { u } => {
                let range = tree.subtree_range(u);
                pp!(seg.fold(range.start, range.end));
            }
        }
    }
}

#[verify::library_checker(
    "vertex_add_subtree_sum",
    include("AdditiveOperation", "HeavyLightDecomposition", "Query", "SegmentTree")
)]
pub fn vertex_add_subtree_sum_hld(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u64, 1_000_000_000>; n], p: [BoundedInt<usize, 499_998>; iter n - 1]);
    let hld = RootedTree::from_ordered_parents(p).hld();
    let mut b = vec![0; n];
    for (v, x) in a.into_iter().enumerate() {
        b[hld.index(v)] = x;
    }
    let mut seg = SegmentTree::<AdditiveOperation<_>>::from_vec(b);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { u, x } => seg.update(hld.index(u), x),
            Query::Sum { u } => {
                pp!(seg.fold(hld.subtree_range(u)));
            }
        }
    }
}
