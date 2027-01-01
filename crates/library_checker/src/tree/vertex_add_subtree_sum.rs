use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation,
    data_structure::{SegmentTree, SimdAddI64, SimdBinaryIndexedTree},
    tree::RootedTree,
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Add { u: u32, x: u32 }
        1 => Sum { u: u32 }
    }
}

#[verify::library_checker(
    "vertex_add_subtree_sum",
    include("SimdAdd", "DfsPreorder", "Query", "SimdBinaryIndexedTree"),
    huge_pages
)]
pub fn vertex_add_subtree_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [u32; n], p: [u32; iter n - 1]);
    let tree = RootedTree::from_ordered_parents(p.map(|v| v as usize)).dfs_preorder();
    sc!(queries: [Query; q]);
    let keys = tree
        .rearrange(&a)
        .into_iter()
        .map(|x| std::num::Wrapping(i64::from(x)));
    let mut seg = SimdBinaryIndexedTree::<SimdAddI64>::from_keys(keys);
    let mut answers = Vec::with_capacity(q);
    for (i, query) in queries.iter().enumerate() {
        if let Some(&Query::Add { u, .. } | &Query::Sum { u }) = queries.get(i + 24) {
            tree.prefetch(u as usize);
        }
        match *query {
            Query::Add { u, x } => {
                seg.update(tree.dfs_index(u as usize), std::num::Wrapping(i64::from(x)))
            }
            Query::Sum { u } => {
                let range = tree.subtree_range(u as usize);
                answers.push(seg.fold(range.start, range.end).0 as u64);
            }
        }
    }
    pp!(@words answers);
}

#[verify::library_checker(
    "vertex_add_subtree_sum",
    include("AdditiveOperation", "HeavyLightDecomposition", "Query", "SegmentTree")
)]
pub fn vertex_add_subtree_sum_hld(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u64, 1_000_000_000>; n], p: [BoundedInt<usize, 499_998>; iter n - 1]);
    let hld = RootedTree::from_ordered_parents(p).hld();
    let mut seg = SegmentTree::<AdditiveOperation<_>>::from_vec(hld.rearrange(&a));
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Add { u, x } => seg.update(hld.index(u as usize), u64::from(x)),
            Query::Sum { u } => {
                pp!(seg.fold(hld.subtree_range(u as usize)));
            }
        }
    }
}
