use competitive::prelude::*;
use competitive::{
    data_structure::RadixHeapU64,
    graph::{DirectedGraphScanner, ShortestPathExt},
    tools::UsizeFromU32,
};

#[verify::library_checker(
    "shortest_path",
    include("SparseGraph", "shortest_path", "RadixHeap"),
    huge_pages
)]
pub fn shortest_path(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, s, t, (g, c): @DirectedGraphScanner::<UsizeFromU32, u32>::new(n, m));
    let sp = g
        .standard_sp_additive()
        .with_parent()
        .with_queue::<RadixHeapU64<_>>()
        .dijkstra_to([s], t, |eid| u64::from(c[eid]));
    if let Some(path) = sp.path_to(&g, t) {
        pp!(sp.dist[t], path.len() - 1; @it2d path.windows(2));
    } else {
        pp!(-1);
    }
}
