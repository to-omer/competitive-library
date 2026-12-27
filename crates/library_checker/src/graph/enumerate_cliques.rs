use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::num::{One, Zero, mint_basic::MInt998244353 as M};
use competitive::prelude::*;

#[verify::library_checker("enumerate_cliques", include("enumerate_cliques", "MInt"))]
pub fn enumerate_cliques(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, x: [M; n], (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 99>>::new(n, m));
    let mut sum = M::zero();
    graph.for_each_clique(M::one(), |&product, v| {
        let product = product * x[v];
        sum += product;
        product
    });
    pp!(sum);
}
