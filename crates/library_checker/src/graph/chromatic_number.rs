use competitive::algorithm::chromatic_number as chromatic_number_library;
use competitive::prelude::*;

#[verify::library_checker("chromatic_number", include("chromatic_number"))]
pub fn chromatic_number(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, uv: [(BoundedInt<usize, 19>, BoundedInt<usize, 19>); m]);
    pp!(chromatic_number_library(n, &uv));
}
