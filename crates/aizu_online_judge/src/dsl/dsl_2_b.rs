use competitive::prelude::*;
use competitive::{algebra::AdditiveOperation, data_structure::SegmentTree};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Update { x: BoundedInt<Usize1, 100_000>, y: BoundedInt<usize, 1_000> }
        1 => Fold { x: BoundedInt<Usize1, 100_000>, y: BoundedInt<usize, 100_000> }
    }
}

#[verify::aizu_online_judge("DSL_2_B", include("AdditiveOperation", "Query", "SegmentTree"))]
pub fn dsl_2_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut seg = SegmentTree::<AdditiveOperation<_>>::new(n);
    for query in sv!([Query; iter q]) {
        match query {
            Query::Update { x, y } => {
                seg.update(x, y as i32);
            }
            Query::Fold { x, y } => {
                pp!(seg.fold(x..y));
            }
        }
    }
}
