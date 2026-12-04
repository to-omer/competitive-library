use competitive::math::primitive_roots;
use competitive::prelude::*;

#[verify::library_checker("primitive_root", include("primitive_root"))]
pub fn primitive_root(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q, p: [u64; iter q]);
    for root in primitive_roots(p) {
        pp!(root);
    }
}
