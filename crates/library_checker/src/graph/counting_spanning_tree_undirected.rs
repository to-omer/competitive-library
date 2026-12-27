use competitive::prelude::*;
use competitive::{
    algebra::AddMulOperation, graph::UndirectedEdgeListGraphScanner,
    num::mint_basic::MInt998244353 as M,
};

#[verify::library_checker(
    "counting_spanning_tree_undirected",
    include("count_spanning_tree", "MInt")
)]
pub fn counting_spanning_tree_undirected(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 499>>::new(n, m));
    pp!(graph.count_spanning_trees::<AddMulOperation<M>>());
}
