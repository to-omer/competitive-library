use competitive::prelude::*;
use competitive::string::Eertree;

#[verify::library_checker("eertree", include("Eertree"), huge_pages)]
pub fn eertree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: Bytes);
    let tree = Eertree::new(&s);
    pp!(tree.node_size() - 2);
    for v in 2..tree.node_size() {
        pp!(tree.parent(v) as isize - 1, tree.link(v) - 1);
    }
    pp!(@it tree.suffixes().iter().map(|&x| x - 1));
}
