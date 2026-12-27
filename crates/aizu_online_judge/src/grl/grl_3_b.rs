use competitive::graph::LowLink;
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_3_B", include("LowLink"))]
pub fn grl_3_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(vs, es, edges: [(BoundedInt<usize, 99_999>, BoundedInt<usize, 99_999>); iter es]);
    let mut bridge = LowLink::from_edges(vs, edges).bridge;
    bridge.sort_unstable();
    for (u, v) in bridge.into_iter() {
        pp!(u, v);
    }
}
