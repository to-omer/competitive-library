use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, data_structure::Imos2D};

#[verify::aizu_online_judge("DSL_5_B", include("AdditiveOperation", "Imos2D"))]
pub fn dsl_5_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, xyxy: [(BoundedInt<usize, 999>, BoundedInt<usize, 999>, BoundedInt<usize, 1_000>, BoundedInt<usize, 1_000>); iter n]);
    let mut imos = Imos2D::<AdditiveOperation<i32>>::new(1000, 1000);
    for (x1, y1, x2, y2) in xyxy {
        imos.update(x1..x2, y1..y2, 1);
    }
    pp!(imos.into_vec().into_iter().max().unwrap());
}
