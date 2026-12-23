use competitive::math::count_squarefrees;
use competitive::prelude::*;

#[verify::library_checker("counting_squarefrees", include("count_squarefrees"))]
pub fn counting_squarefrees(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n: u64);
    pp!(count_squarefrees(n));
}
