use competitive::combinatorial_optimization::largest_rectangle;
use competitive::prelude::*;

#[verify::aizu_online_judge("DPL_3_C", include("largest_pattern"), huge_pages)]
pub fn dpl_3_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, h: [BoundedInt<usize, 1_000_000_000>; n]);
    pp!(largest_rectangle(&h));
}
