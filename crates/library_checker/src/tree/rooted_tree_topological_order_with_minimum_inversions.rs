use competitive::prelude::*;
use competitive::tree::RootedTree;

#[verify::library_checker(
    "rooted_tree_topological_order_with_minimum_inversions",
    include("optimal_product"),
    huge_pages
)]
pub fn rooted_tree_topological_order_with_minimum_inversions(
    reader: impl Read,
    writer: impl Write,
) {
    prepare_io!(reader, writer);
    sc!(n, p: [BoundedInt<usize, 199_998>; iter n - 1]);
    let tree = RootedTree::from_ordered_parents(p);
    sc!(c: [BoundedInt<usize, 1_000_000_000>; n], d: [BoundedInt<usize, 1_000_000_000>; n]);
    let (cost, ord) = tree.minimum_inversions(|u| (c[u], d[u]));
    pp!(cost; @it ord);
}
