use competitive::prelude::*;
use competitive::{algebra::MinOperation, data_structure::SegmentTree};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => Update { x: BoundedInt<usize, 99_999>, y: BoundedInt<usize, 2_147_483_646> }
        1 => Fold { x: BoundedInt<usize, 99_999>, y: BoundedInt<usize, 99_999> }
    }
}

#[verify::aizu_online_judge("DSL_2_A", include("MinOperation", "Query", "SegmentTree"))]
pub fn dsl_2_a(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q);
    let mut seg = SegmentTree::<MinOperation<_>>::new(n);
    sc!(queries: [Query; iter q]);
    for query in queries {
        match query {
            Query::Update { x, y } => {
                seg.set(x, y as i32);
            }
            Query::Fold { x, y } => {
                pp!(seg.fold(x..=y));
            }
        }
    }
}
