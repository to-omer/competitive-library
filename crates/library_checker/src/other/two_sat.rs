use competitive::graph::TwoSatisfiability;
use competitive::prelude::*;

#[verify::library_checker("two_sat", include("TwoSatisfiability"), huge_pages)]
pub fn two_sat(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(_p: &str, _cnf: &str, n, m, ab: [BoundedInt<i32, 500_000>; 3 * m]);
    let (ab, _) = ab.as_chunks();
    let mut two_sat = TwoSatisfiability::with_capacity(n, m);
    for &[a, b, _] in ab {
        two_sat.add_clause(
            a.unsigned_abs() as usize - 1,
            a > 0,
            b.unsigned_abs() as usize - 1,
            b > 0,
        );
    }
    if let Some(v) = two_sat.two_satisfiability() {
        let ans = v
            .into_iter()
            .enumerate()
            .map(|(i, v)| if v { i as i32 + 1 } else { -(i as i32 + 1) });
        pp!("s SATISFIABLE"; "v", @it ans, 0, !);
    } else {
        pp!("s UNSATISFIABLE");
    }
}
