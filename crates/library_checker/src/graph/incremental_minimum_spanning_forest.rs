use competitive::graph::IncrementalMinimumSpanningForest;
use competitive::prelude::*;

#[verify::library_checker(
    "incremental_minimum_spanning_forest",
    include("IncrementalMinimumSpanningForest"),
    huge_pages
)]
pub fn incremental_minimum_spanning_forest(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, edges: [[u32; const 3]; m]);
    let mut forest = IncrementalMinimumSpanningForest::new(n);
    let mut ans = Vec::with_capacity(m);
    forest.add_edges(
        edges.iter().map(|&[u, v, w]| (u as usize, v as usize, w)),
        |e| ans.push(e.map_or(-1, |(id, _)| id as i32)),
    );
    pp!(@words ans);
}
