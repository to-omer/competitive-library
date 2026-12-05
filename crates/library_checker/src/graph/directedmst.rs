use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, graph::EdgeListGraphScanner, tools::UsizeFromU32};

#[verify::library_checker(
    "directedmst",
    include("AdditiveOperation", "minimum_spanning_arborescence")
)]
pub fn directedmst(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, s, (graph, w): @EdgeListGraphScanner::<UsizeFromU32, u32>::new(n, m));
    let res = graph
        .minimum_spanning_arborescence::<AdditiveOperation<_>, _>(s, |u| i64::from(w[u]))
        .unwrap();
    pp!(res.0; @it res.1);
}
