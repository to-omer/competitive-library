use competitive::math::kth_root;
use competitive::prelude::*;

#[verify::library_checker("kth_root_integer", include("kth_root"))]
pub fn kth_root_integer(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(a: u64, k: u32);
        pp!(kth_root(a, k));
    }
}
