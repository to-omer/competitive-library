use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("minimum_spanning_tree", include("minimum_spanning_tree"), huge_pages)]
pub fn minimum_spanning_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, (graph, w): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 499_999>, u32>::new(n, m));
    let span = graph.minimum_spanning_tree(|&eid| w[eid]);
    let total: u64 = w
        .iter()
        .zip(&span)
        .map(|(&x, &b)| u64::from(x) * b as u64)
        .sum();
    let mut ans = vec![0u32; m];
    let mut k = 0;
    for (id, selected) in span.into_iter().enumerate() {
        ans[k] = id as u32;
        k += selected as usize;
    }
    pp!(total; @words &ans[..k]);
}
