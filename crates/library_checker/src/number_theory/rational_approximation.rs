use competitive::prelude::*;
use competitive::{algorithm::SbtNode, num::URational};

#[verify::library_checker("rational_approximation", include("stern_brocot_tree"))]
pub fn rational_approximation(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    for _ in 0..t {
        sc!(n: BoundedInt<u32, 1_000_000_000>, x: BoundedInt<u32, 1_000_000_000>, y: BoundedInt<u32, 1_000_000_000>);
        let sbt = SbtNode::approximate(URational::new_unchecked(x, y), n);
        pp!(sbt.l.num, sbt.l.den, sbt.r.num, sbt.r.den);
    }
}
