use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("eulerian_trail_undirected", include("eulerian_trail"), huge_pages)]
pub fn eulerian_trail_undirected(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n, m, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 199_999>>::new(n, m));
        if let Some((vertices, ids)) = graph.eulerian_trail() {
            pp!("Yes"; @words vertices; @it ids);
        } else {
            pp!("No");
        }
    }
}
