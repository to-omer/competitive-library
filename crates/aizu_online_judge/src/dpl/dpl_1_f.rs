use competitive::combinatorial_optimization::KnapsackProblemSmallValue;
use competitive::prelude::*;

#[verify::aizu_online_judge("DPL_1_F", include("knapsack_problem"))]
pub fn dpl_1_f(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, w: i64, vw: [(BoundedInt<usize, 100>, BoundedInt<i64, 10_000_000>); n]);
    let mut knapsack = KnapsackProblemSmallValue::new(vw.iter().map(|&(v, _)| v).sum::<usize>());
    knapsack.extend01(vw);
    pp!(knapsack.solve(w).unwrap_or_default());
}
