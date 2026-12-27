use competitive::graph::LowLink;
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_3_A", include("LowLink"))]
pub fn grl_3_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(vs, es, edges: [(BoundedInt<usize, 99_999>, BoundedInt<usize, 99_999>); iter es]);
    let mut articulation = LowLink::from_edges(vs, edges).articulation;
    articulation.sort_unstable();
    for u in articulation.into_iter() {
        pp!(u);
    }
}
