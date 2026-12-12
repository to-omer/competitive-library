use competitive::algorithm::CartesianTree;
use competitive::prelude::*;

#[verify::library_checker("cartesian_tree", include("CartesianTree"), huge_pages)]
pub fn cartesian_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [i32; n]);
    let mut ct = CartesianTree::new(&a);
    ct.parents[ct.root] = ct.root;
    pp!(@words ct.parents);
}
