use competitive::prelude::*;
use competitive::tree::RootedTreeScanner;

#[verify::library_checker("tree_diameter", include("tree_diameter"), huge_pages)]
pub fn tree_diameter(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, (tree, weights): @RootedTreeScanner::<BoundedInt<usize, 499_999>, u32>::new(n, 0));
    let (diameter, path) = tree.diameter(|e| weights[e] as u64);
    pp!(diameter, path.len(); @it path);
}
