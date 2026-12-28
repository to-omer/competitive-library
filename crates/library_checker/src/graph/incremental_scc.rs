use competitive::graph::DirectedEdgeListGraphScanner;
use competitive::num::{Zero, mint_basic::MInt998244353 as M};
use competitive::prelude::*;

#[verify::library_checker(
    "incremental_scc",
    include("StronglyConnectedComponent", "MInt"),
    huge_pages
)]
pub fn incremental_scc(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, mut x: [M; n], (graph, _): @DirectedEdgeListGraphScanner::<BoundedInt<usize, 499_999>>::new(n, m));
    let mut events = graph.incremental_scc().into_iter().peekable();
    let mut sum = M::zero();
    for i in 0..m {
        while let Some((_, u, v)) = events.next_if(|&(time, _, _)| time == i) {
            let value = x[v];
            sum += x[u] * value;
            x[u] += value;
        }
        pp!(sum);
    }
}
