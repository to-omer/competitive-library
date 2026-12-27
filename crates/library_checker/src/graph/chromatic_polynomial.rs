use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::num::mint_basic::MInt998244353 as M;
use competitive::prelude::*;

#[verify::library_checker("chromatic_polynomial", include("chromatic_polynomial", "MInt"))]
pub fn chromatic_polynomial(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 19>>::new(n, m));
    pp!(@it graph.chromatic_polynomial::<M>());
}
