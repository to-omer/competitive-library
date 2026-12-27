use competitive::graph::DirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("dominatortree", include("dominator_tree"), huge_pages)]
pub fn dominatortree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, s, (graph, _): @DirectedEdgeListGraphScanner::<BoundedInt<usize, 199_999>>::new(n, m));
    let parents = graph.dominator_tree(s);
    pp!(@it parents.into_iter().map(|v| v as isize));
}
