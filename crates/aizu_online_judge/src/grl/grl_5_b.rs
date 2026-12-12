use competitive::prelude::*;
use competitive::{algebra::MaxOperation, graph::TreeGraphScanner, tree::ReRooting};

#[verify::aizu_online_judge("GRL_5_B", include("MaxOperation", "ReRooting"))]
pub fn grl_5_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, (graph, w): @TreeGraphScanner::<BoundedInt<usize, 9_999>, BoundedInt<u64, 1_000>>::new(n));
    let re = ReRooting::<MaxOperation<u64>, _>::new(&graph, |d, _vid, eid_opt| {
        d + eid_opt.map_or(0, |eid| w[eid])
    });
    pp!(@lf @it re.dp);
}
