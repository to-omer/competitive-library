use competitive::algorithm::{PivotXorBasis, XorSpace};
use competitive::prelude::*;

#[verify::library_checker("intersection_of_f2_vector_spaces", include("XorBasis"))]
pub fn intersection_of_f2_vector_spaces(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n, a: [u64; iter n]);
        let a: PivotXorBasis<30> = a.collect();
        sc!(m, b: [u64; iter m]);
        let b: PivotXorBasis<30> = b.collect();
        let c = a.intersection(&b);
        pp!(c.len(), @words c);
    }
}
