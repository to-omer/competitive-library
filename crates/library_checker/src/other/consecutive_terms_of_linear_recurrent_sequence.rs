use competitive::prelude::*;
use competitive::{
    math::Fps998244353,
    num::{One, montgomery::MInt998244353 as M},
};

#[verify::library_checker(
    "consecutive_terms_of_linear_recurrent_sequence",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn consecutive_terms_of_linear_recurrent_sequence(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(d, k, m, a: [M; d], c: [M; d]);
    let q = Fps998244353::one() - (Fps998244353::from_vec(c) << 1);
    let result = q.consecutive_terms_of_linear_recurrence(a, k..k + m);
    pp!(@words result);
}
