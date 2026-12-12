use competitive::combinatorial_optimization::LongestIncreasingSubsequence;
use competitive::prelude::*;

#[verify::aizu_online_judge("DPL_1_D", include("LongestIncreasingSubsequence"))]
pub fn dpl_1_d(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [BoundedInt<u64, 1_000_000_000>; iter n]);
    let mut lis = LongestIncreasingSubsequence::new();
    lis.extend(a);
    pp!(lis.longest_length());
}
