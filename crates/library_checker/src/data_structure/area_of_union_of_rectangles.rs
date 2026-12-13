use competitive::{geometry::area_of_union_of_rectangles as union_area, prelude::*};

#[verify::library_checker(
    "area_of_union_of_rectangles",
    include("area_of_union_of_rectangles"),
    huge_pages
)]
pub fn area_of_union_of_rectangles(reader: impl Read, writer: impl Write) {
    prepare_io!(buffered; reader, writer);
    sc!(n, rectangles: [(BoundedInt<u64, 1_000_000_000>, BoundedInt<u64, 1_000_000_000>, BoundedInt<u64, 1_000_000_000>, BoundedInt<u64, 1_000_000_000>); n]);
    pp!(union_area(&rectangles));
}
