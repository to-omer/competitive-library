use competitive::graph::UndirectedSparseGraph;
use competitive::prelude::*;
use competitive::tree::LowestCommonAncestor;

#[verify::library_checker("lca", include("EulerTour"), huge_pages)]
pub fn lca(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, p: [BoundedInt<usize, 499_998>; iter n - 1]);
    let mut parents = vec![!0];
    parents.extend(p);
    let lca = LowestCommonAncestor::from_parents(&parents);
    sc!(queries: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 499_999>); iter q]);
    pp!(@lf @it queries.map(|(u, v)| lca.lca(u, v)));
}

#[verify::library_checker("lca", include("HeavyLightDecomposition"))]
pub fn lca_hld(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, p: [BoundedInt<usize, 499_998>; iter n - 1]);
    let edges = p.enumerate().map(|(i, p)| (i + 1, p)).collect();
    let graph = UndirectedSparseGraph::from_edges(n, edges);
    let hld = graph.hld(0);
    sc!(queries: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 499_999>); iter q]);
    pp!(@lf @it queries.map(|(u, v)| hld.lca(u, v)));
}
