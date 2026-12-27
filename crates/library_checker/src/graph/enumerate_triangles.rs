use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::num::mint_basic::MInt998244353 as M;
use competitive::prelude::*;

#[verify::library_checker("enumerate_triangles", include("enumerate_triangles", "MInt"))]
pub fn enumerate_triangles(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, x: [M; n], (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 99_999>>::new(n, m));
    pp!(graph.sum_triangle_products::<_, u64>(&x));
}
