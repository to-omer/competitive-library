use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation,
    data_structure::{CompressedSegmentTree2d, PointAddRectangleFold},
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    #[derive(Clone, Copy)]
    enum Query: u8 {
        0 => Add { x: u32, y: u32, w: u64 }
        1 => Sum { l: u32, d: u32, r: u32, u: u32 }
    }
}

#[verify::library_checker(
    "point_add_rectangle_sum",
    include("AdditiveOperation", "Query", "RectangleFold"),
    huge_pages
)]
pub fn point_add_rectangle_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, xyw: [(u32, u32, BoundedInt<i64, 1_000_000_000>); iter n]);
    let mut fold = PointAddRectangleFold::<_, _, AdditiveOperation<i64>>::with_capacity(n, q);
    for (x, y, w) in xyw {
        fold.add(x, y, w);
    }
    sc!(queries: [Query; iter q]);
    for query in queries {
        match query {
            Query::Add { x, y, w } => fold.add(x, y, w as i64),
            Query::Sum { l, d, r, u } => {
                fold.query(l..r, d..u);
            }
        }
    }
    pp!(@lf @it fold.execute());
}

#[verify::library_checker(
    "point_add_rectangle_sum",
    include("AdditiveOperation", "CompressedSegmentTree", "Query")
)]
pub fn point_add_rectangle_sum_compressed_segment_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, xyw: [(u32, u32, u64); n], queries: [Query; q]);
    let points: Vec<_> = xyw
        .iter()
        .map(|&(x, y, _)| (x, (y,)))
        .chain(queries.iter().filter_map(|&query| {
            if let Query::Add { x, y, .. } = query {
                Some((x, (y,)))
            } else {
                None
            }
        }))
        .collect();

    let mut seg = CompressedSegmentTree2d::<AdditiveOperation<u64>, _, _>::new(&points);
    for &(x, y, w) in &xyw {
        seg.update(&(x, (y,)), &w);
    }

    for query in queries {
        match query {
            Query::Add { x, y, w } => {
                seg.update(&(x, (y,)), &w);
            }
            Query::Sum { l, d, r, u } => {
                let ans = seg.fold(&(l..r, (d..u,)));
                pp!(ans);
            }
        }
    }
}
