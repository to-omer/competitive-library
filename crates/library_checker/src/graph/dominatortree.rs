use competitive::graph::dominator_tree;
use competitive::prelude::*;

#[verify::library_checker("dominatortree", include("dominator_tree"), huge_pages)]
pub fn dominatortree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, s, edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); iter m]);
    let parents = dominator_tree(n, s, edges);
    pp!(@it parents.into_iter().map(|v| v as isize));
}
