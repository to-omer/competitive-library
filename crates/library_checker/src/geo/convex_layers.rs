use competitive::{geometry::convex_layers as convex_layers_library, num::Complex, prelude::*};

#[verify::library_checker("convex_layers", include("convex_layers"), huge_pages)]
pub fn convex_layers(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, ps: [Complex<BoundedInt<i64, 1_000_000>>; n]);
    pp!(@lf @it convex_layers_library(&ps));
}
