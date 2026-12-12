use competitive::algorithm::solve_01_on_tree;
use competitive::prelude::*;

#[verify::library_checker(
    "rooted_tree_topological_order_with_minimum_inversions",
    include("01_on_tree")
)]
pub fn rooted_tree_topological_order_with_minimum_inversions(
    reader: impl Read,
    writer: impl Write,
) {
    prepare_io!(reader, writer);
    sc!(n, p: [BoundedInt<usize, 199_998>; n - 1], c: [BoundedInt<usize, 1_000_000_000>; n], d: [BoundedInt<usize, 1_000_000_000>; n]);
    let (cost, ord) = solve_01_on_tree(n, |u| (c[u], d[u]), 0, |u| p[u - 1]);
    pp!(cost; @it ord);
}
