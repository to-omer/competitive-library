//! algebra

use crate::num::{Bounded, MInt, MIntBase, MIntConvert, One, Zero};
use crate::tools::AssociatedValue;

#[codesnip::entry("MonoidAct")]
pub use self::action::*;
#[codesnip::entry("LazyMapMonoid")]
pub use self::lazy_map::*;
#[codesnip::entry("RangeSumRangeLinearMod32")]
pub use self::lazy_map_mod32::RangeSumRangeLinearMod32;
#[codesnip::entry("algebra")]
pub use self::magma::*;
#[codesnip::entry("MapMonoid")]
pub use self::map_monoid::*;
pub use self::operations::*;
#[codesnip::entry("ring")]
pub use self::ring::*;
pub use self::ring_operations::*;

#[codesnip::entry(
    "MonoidAct",
    include("TupleOperation", "LastOperation", "LinearOperation")
)]
mod action;
#[codesnip::entry(
    "LazyMapMonoid",
    include(
        "MonoidAct",
        "MapMonoid",
        "AdditiveOperation",
        "ArrayOperation",
        "MaxOperation",
        "MinOperation",
        "CountingOperation",
        "bounded"
    )
)]
mod lazy_map;
#[codesnip::entry("RangeSumRangeLinearMod32", include("LazyMapMonoid", "MIntBase"))]
mod lazy_map_mod32;
#[cfg_attr(nightly, codesnip::entry("algebra"))]
mod magma;
#[codesnip::entry("MapMonoid", include("TupleOperation", "ReverseOperation"))]
mod map_monoid;
mod operations;
#[codesnip::entry(
    "ring",
    include("algebra", "AdditiveOperation", "MultiplicativeOperation")
)]
mod ring;
mod ring_operations;
