use competitive::combinatorial_optimization::SubsetSumProblem;
use competitive::prelude::*;

#[verify::aizu_online_judge("ALDS1_5_A", include("SubsetSumProblem"))]
pub fn alds1_5_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, a: [usize; iter n]);
    let mut sums = SubsetSumProblem::new(2000);
    sums.extend(a);
    sc!(q, targets: [usize; iter q]);
    for target in targets {
        pp!(if sums.contains(target) { "yes" } else { "no" });
    }
}
