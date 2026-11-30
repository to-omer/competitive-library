use competitive::algorithm::CartesianTree;
use competitive::prelude::*;

#[verify::library_checker("cartesian_tree", include("CartesianTree"))]
pub fn cartesian_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [i32; n]);
    let ct = CartesianTree::new(&a);
    pp!(@words_iter ct.parents.iter().map(|&p| if p == !0 { ct.root } else { p }));
}
