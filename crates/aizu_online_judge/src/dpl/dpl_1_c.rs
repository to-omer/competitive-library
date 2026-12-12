use competitive::combinatorial_optimization::KnapsackProblemSmallWeight;
use competitive::prelude::*;

#[verify::aizu_online_judge("DPL_1_C", include("knapsack_problem"))]
pub fn dpl_1_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, w, vw: [(BoundedInt<i64, 1_000>, BoundedInt<usize, 1_000>); iter n]);
    let mut knapsack = KnapsackProblemSmallWeight::new(w);
    knapsack.extend(vw);
    pp!(knapsack.solve().unwrap_or_default());
}
