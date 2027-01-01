use competitive::prelude::*;
use competitive::{
    data_structure::SimdAddI64, graph::UndirectedEdgeListGraphScanner, tree::TreePathPointAddQuery,
};

#[verify::library_checker(
    "vertex_add_path_sum",
    include("SimdAdd", "TreePathPointAdd"),
    huge_pages
)]
pub fn vertex_add_path_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<i64, 1_000_000_000>; n],
        (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 499_999>>::new(n, n - 1));
    let a: Vec<_> = a.into_iter().map(std::num::Wrapping).collect();
    sc!(queries: [[u32; const 3]; q]);
    let root = graph.edges().next().map_or(0, |&(u, _)| u);
    let tree = graph.rooted_tree(root).tree_path_index();
    let mut fold = tree.build_point_add::<SimdAddI64>(&a);
    let answers = fold.fold_batch(queries.into_iter().map(|[kind, u, x]| {
        let u = u as usize;
        if kind == 0 {
            TreePathPointAddQuery::Add {
                v: u,
                x: std::num::Wrapping(i64::from(x)),
            }
        } else {
            TreePathPointAddQuery::Fold { u, v: x as usize }
        }
    }));
    let answers: Vec<_> = answers.into_iter().map(|x| x.0).collect();
    pp!(@words answers);
}
