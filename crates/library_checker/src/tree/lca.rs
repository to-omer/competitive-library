use competitive::prelude::*;
use competitive::tree::RootedTree;

#[verify::library_checker("lca", include("EulerTour"), huge_pages)]
pub fn lca(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, p: [BoundedInt<usize, 499_998>; iter n - 1]);
    let lca = RootedTree::from_ordered_parents(p).lca();
    sc!(queries: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 499_999>); iter q]);
    pp!(@lf @it queries.map(|(u, v)| lca.lca(u, v)));
}

#[verify::library_checker("lca", include("HeavyLightDecomposition"))]
pub fn lca_hld(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, p: [BoundedInt<usize, 499_998>; iter n - 1]);
    let tree = RootedTree::from_ordered_parents(p);
    let hld = tree.hld();
    sc!(queries: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 499_999>); iter q]);
    pp!(@lf @it queries.map(|(u, v)| hld.lca(u, v)));
}
