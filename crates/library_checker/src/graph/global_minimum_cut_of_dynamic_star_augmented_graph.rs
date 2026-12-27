use competitive::graph::{DynamicStarMinimumCut, UndirectedEdgeListGraphScanner};
use competitive::prelude::*;

#[verify::library_checker(
    "global_minimum_cut_of_dynamic_star_augmented_graph",
    include("DynamicStarMinimumCut")
)]
pub fn global_minimum_cut_of_dynamic_star_augmented_graph(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, q, star: [BoundedInt<u64, 1_000_000_000>; n], (graph, weights): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 3_999>, BoundedInt<u64, 1_000_000_000>>::new(n, m));
    let mut cut = DynamicStarMinimumCut::new(star, &graph, |i| weights[i]);
    for _ in 0..q {
        sc!(v: BoundedInt<usize, 3_999>, w: BoundedInt<u64, 1_000_000_000>);
        cut.set_weight(v, w);
        pp!(cut.minimum_cut());
    }
}
