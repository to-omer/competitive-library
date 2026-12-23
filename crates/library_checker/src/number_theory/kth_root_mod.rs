use competitive::math::mod_kth_root;
use competitive::prelude::*;

#[verify::library_checker("kth_root_mod", include("mod_kth_root"))]
pub fn kth_root_mod(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(k: u64, y: u64, p: u64);
        if let Some(x) = mod_kth_root(y, k, p) {
            pp!(x);
        } else {
            pp!("-1");
        }
    }
}
