use competitive::prelude::*;
use competitive::{
    algebra::LinearOperation,
    data_structure::{AffineFraction, DaryInvertibleCompositeKernel, InvertibleAffine},
    graph::UndirectedEdgeListGraphScanner,
    num::mint_basic::MInt998244353 as M,
    tree::{RootedTreeScanner, TreePathFoldQuery},
};

#[verify::library_checker(
    "vertex_set_path_composite",
    include("DaryInvertibleCompositeKernel", "TreePathFold"),
    huge_pages
)]
pub fn vertex_set_path_composite(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, initial: [[u32; const 2]; n],
        (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 199_999>>::new(n, n - 1),
        queries: [[u32; const 4]; q]);
    let root = graph.edges().next().map_or(0, |&(u, _)| u);
    let tree = graph.rooted_tree(root).tree_path_index();
    let mut keys = Vec::with_capacity(n + q);
    for [a, b] in initial {
        keys.push(InvertibleAffine::new(
            M::new_unchecked(a),
            M::new_unchecked(b),
        ));
    }
    for &[kind, _, a, b] in &queries {
        if kind == 0 {
            keys.push(InvertibleAffine::new(
                M::new_unchecked(a),
                M::new_unchecked(b),
            ));
        }
    }
    InvertibleAffine::prepare(&mut keys);
    let mut fold = tree.build_fold::<DaryInvertibleCompositeKernel>(&keys[..n]);
    let mut updates = keys[n..].iter();
    let mut arguments = Vec::with_capacity(q);
    let results = fold.fold_batch(queries.into_iter().map(|[kind, u, v, x]| {
        if kind == 0 {
            TreePathFoldQuery::Set {
                v: u as usize,
                x: *updates.next().unwrap(),
            }
        } else {
            arguments.push(M::new_unchecked(x));
            TreePathFoldQuery::Fold {
                u: u as usize,
                v: v as usize,
            }
        }
    }));
    let answers = AffineFraction::apply_many(results.into_iter().zip(arguments));
    pp!(@words answers);
}

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Set { p: BoundedInt<usize, 199_999>, cd: (M, M) }
        1 => Apply { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999>, x: M }
    }
}

#[verify::library_checker(
    "vertex_set_path_composite",
    include("HeavyLightDecomposition", "LinearOperation", "Query")
)]
pub fn vertex_set_path_composite_hld(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, ab: [(M, M); n], (tree, _): @RootedTreeScanner::<BoundedInt<usize, 199_999>>::new(n, 0));
    let hld = tree.hld();
    let mut fold = hld.build_fold::<LinearOperation<_>>(&ab);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Set { p, cd } => {
                fold.set(p, cd);
            }
            Query::Apply { u, v, x } => {
                let (a, b) = fold.fold_vertices(u, v);
                pp!(a * x + b);
            }
        }
    }
}
