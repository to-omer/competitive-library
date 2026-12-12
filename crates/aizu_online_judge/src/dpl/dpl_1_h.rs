use competitive::combinatorial_optimization::ZeroOneKnapsackProblemSmallItems;
use competitive::prelude::*;

#[verify::aizu_online_judge("DPL_1_H", include("knapsack_problem"))]
pub fn dpl_1_h(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, w: i64, vw: [(BoundedInt<i64, 1_000_000_000_000_000>, BoundedInt<i64, 1_000_000_000_000_000>); iter n]);
    let mut knapsack = ZeroOneKnapsackProblemSmallItems::new();
    knapsack.extend(vw);
    pp!(knapsack.solve(w));
}
