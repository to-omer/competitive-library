use competitive::prelude::*;
use competitive::{algebra::MaxOperation, tree::RootedTreeScanner};

#[verify::aizu_online_judge("GRL_5_B", include("MaxOperation", "ReRooting"))]
pub fn grl_5_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, (tree, w): @RootedTreeScanner::<BoundedInt<usize, 9_999>, BoundedInt<u64, 1_000>>::new(n, 0));
    let re = tree.reroot::<MaxOperation<u64>>(|&d, _| d, |&d, _, _, e| d + w[e]);
    pp!(@lf @it re);
}
