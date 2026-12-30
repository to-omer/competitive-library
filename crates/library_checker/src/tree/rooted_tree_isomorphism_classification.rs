use competitive::prelude::*;
use competitive::tree::RootedTree;

#[verify::library_checker(
    "rooted_tree_isomorphism_classification",
    include("tree_isomorphism"),
    huge_pages
)]
pub fn rooted_tree_isomorphism_classification(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, p: [BoundedInt<usize, 499_998>; iter n - 1]);
    let (count, classes) = RootedTree::from_ordered_parents(p).subtree_classes();
    pp!(count; @it classes);
}
