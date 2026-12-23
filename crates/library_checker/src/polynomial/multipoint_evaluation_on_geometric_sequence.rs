use competitive::prelude::*;
use competitive::{math::Fps998244353, num::montgomery::MInt998244353 as M};

#[verify::library_checker(
    "multipoint_evaluation_on_geometric_sequence",
    include("FormalPowerSeries"),
    huge_pages
)]
pub fn multipoint_evaluation_on_geometric_sequence(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m, a: M, r: M, c: [M; n; capacity (n + m - 1).next_power_of_two()]);
    let f = Fps998244353::from_vec(c);
    pp!(@words f.multipoint_evaluation_geometric(a, r, m));
}
