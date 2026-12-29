use competitive::prelude::*;
use competitive::tree::RootedTreeScanner;

#[verify::aizu_online_judge("GRL_5_A", include("tree_diameter"))]
pub fn grl_5_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, (tree, w): @RootedTreeScanner::<BoundedInt<usize, 99_999>, BoundedInt<u64, 1_000>>::new(n, 0));
    let (ans, _) = tree.diameter(|e| w[e]);
    pp!(ans);
}
