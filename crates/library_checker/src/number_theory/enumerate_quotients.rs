use competitive::algorithm::FloorQuotientIndex;
use competitive::prelude::*;
use competitive::tools::Increasing;

#[verify::library_checker("enumerate_quotients", include("QuotientIndex", "Increasing"))]
pub fn enumerate_quotients(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n);
    let qi = FloorQuotientIndex::new(n);
    pp!(qi.len(); Increasing::new(qi.len(), |range| qi.values_in(range)));
}
