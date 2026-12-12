use competitive::graph::{LowLink, UndirectedGraphScanner};
use competitive::prelude::*;

#[verify::aizu_online_judge("GRL_3_B", include("LowLink"))]
pub fn grl_3_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(vs, es, (graph, _): @UndirectedGraphScanner::<BoundedInt<usize, 99_999>, ()>::new(vs, es));
    let mut bridge = LowLink::new(&graph).bridge;
    bridge.sort_unstable();
    for (u, v) in bridge.into_iter() {
        pp!(u, v);
    }
}
