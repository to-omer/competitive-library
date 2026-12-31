//! algorithm

use crate::algebra::{Field, Invertible, Magma, Monoid, ProductSum, SemiRing, Unital};
use crate::data_structure::{
    BitSet, FibonacciHasheru64, RankSelectBitSet, RankSelectDictionaries, UnionFind,
};
use crate::graph::{Graph, Neighbor, TopologicalSortExt, UsizeGraph, VertexMap};
use crate::math::{Convolve998244353, ConvolveSteps, Matrix};
use crate::num::{
    Dyadic, MInt, MIntBase, One, RangeBoundsExt, URational, Unsigned, Zero, montgomery,
};
use crate::tools::{RandomSpec, SerdeByteStr, Xorshift, prefetch_block};
#[cfg(target_arch = "x86_64")]
use crate::tools::{SimdBackend, simd_backend};

#[codesnip::entry("automata_learning")]
pub use self::automata_learning::*;
#[codesnip::entry("baby_step_giant_step")]
pub use self::baby_step_giant_step::baby_step_giant_step;
#[codesnip::entry("binary_search")]
pub use self::binary_search::{Bisect, SliceBisectExt, binary_search, parallel_binary_search};
#[codesnip::entry("BitDp")]
pub use self::bitdp::{BitDpExt, Combinations, Subsets};
#[codesnip::entry("CartesianTree")]
pub use self::cartesian_tree::CartesianTree;
#[codesnip::entry("chromatic_number")]
pub use self::chromatic_number::chromatic_number;
#[codesnip::entry("combinations")]
pub use self::combinations::SliceCombinationsExt;
#[codesnip::entry("ConvexHullTrick")]
pub use self::convex_hull_trick::ConvexHullTrick;
#[codesnip::entry("Doubling")]
pub use self::doubling::Doubling;
#[codesnip::entry("dyadic_ranges")]
pub use self::dyadic_ranges::dyadic_ranges;
#[codesnip::entry("esper")]
pub use self::esper::{EsperEstimator, EsperSolver};
#[codesnip::entry("GameAnalyzer")]
pub use self::game_analyzer::*;
#[codesnip::entry("HornSatisfiability")]
pub use self::horn_satisfiability::HornSatisfiability;
#[codesnip::entry("inversion_count")]
pub use self::inversion_count::{adjacent_swap_distance, inversion_count};
#[codesnip::entry("LinearBasis")]
pub use self::linear_basis::{LinearBasis, WeightedLinearBasis};
#[codesnip::entry("number_of_increasing_sequences_between")]
pub use self::number_of_increasing_sequences_between::{
    number_of_increasing_sequences_between, number_of_increasing_sequences_between_998244353,
};
pub use self::other::*;
#[codesnip::entry("previous_occurrences")]
pub use self::previous_occurrences::previous_occurrences;
#[codesnip::entry("QuotientIndex")]
pub use self::quotient_index::{CeilQuotientIndex, FloorQuotientIndex};
#[codesnip::entry("RhoPath")]
pub use self::rho_path::RhoPath;
#[codesnip::entry("smawk")]
pub use self::smawk::smawk;
#[codesnip::entry("sort")]
pub use self::sort::{RadixSortKey, SliceSortExt};
#[codesnip::entry("SqrtDecomposition")]
pub use self::sqrt_decomposition::{
    RangeUpdateRangeFoldSqrtDecomposition, SqrtDecomposition, SqrtDecompositionBuckets,
};
#[codesnip::entry("static_range_count_distinct")]
pub use self::static_range_count_distinct::static_range_count_distinct;
#[codesnip::entry("static_range_inversions")]
pub use self::static_range_inversions::static_range_inversions;
#[codesnip::entry("static_range_mode")]
pub use self::static_range_mode::static_range_mode;
#[codesnip::entry("stern_brocot_tree")]
pub use self::stern_brocot_tree::{SbtNode, SbtPath, SternBrocotTree, rational_binary_search};
#[codesnip::entry("ternary_search")]
pub use self::ternary_search::{golden_ternary_search, piecewise_ternary_search, ternary_search};
#[codesnip::entry("ToddCoxeter")]
pub use self::todd_coxeter::ToddCoxeter;
#[codesnip::entry("XorBasis")]
pub use self::xorbasis::{
    PivotXorBasis, RangeXorBasis, UndoableXorBasis, WeightedXorBasis, XorBasis, XorBasisBase,
    XorSpace,
};

#[codesnip::entry(
    "automata_learning",
    include("BitSet", "coding", "Matrix", "random_generator")
)]
mod automata_learning;
#[codesnip::entry("baby_step_giant_step", include("algebra"))]
mod baby_step_giant_step;
#[codesnip::entry]
mod binary_search;
#[codesnip::entry("BitDp", include("zero_one"))]
mod bitdp;
#[codesnip::entry("CartesianTree")]
mod cartesian_tree;
#[codesnip::entry("chromatic_number")]
mod chromatic_number;
#[codesnip::entry("combinations")]
mod combinations;
#[codesnip::entry("ConvexHullTrick")]
mod convex_hull_trick;
#[codesnip::entry("Doubling", include("algebra"))]
mod doubling;
#[codesnip::entry("dyadic_ranges")]
mod dyadic_ranges;
#[codesnip::entry("esper", include("Matrix"))]
mod esper;
#[codesnip::entry(
    "GameAnalyzer",
    include("Graph", "Dyadic", "ClosureGraph", "topological_sort")
)]
mod game_analyzer;
#[codesnip::entry("HornSatisfiability")]
mod horn_satisfiability;
#[codesnip::entry("inversion_count", include("RankSelectBitSet", "sort"))]
mod inversion_count;
#[codesnip::entry("LinearBasis", include("ring"))]
mod linear_basis;
#[cfg_attr(nightly, codesnip::entry)]
mod mo_algorithm;
#[codesnip::entry(
    "number_of_increasing_sequences_between",
    include("NumberTheoreticTransform")
)]
mod number_of_increasing_sequences_between;
mod other;
#[codesnip::entry("previous_occurrences", include("FibonacciHash", "avx_helper"))]
mod previous_occurrences;
#[codesnip::entry("QuotientIndex")]
mod quotient_index;
#[codesnip::entry("RhoPath")]
mod rho_path;
#[codesnip::entry("smawk")]
mod smawk;
#[codesnip::entry("sort")]
mod sort;
#[codesnip::entry("SqrtDecomposition", include("algebra", "discrete_steps"))]
mod sqrt_decomposition;
#[codesnip::entry(
    "static_range_count_distinct",
    include("RankSelectBitSet", "previous_occurrences")
)]
mod static_range_count_distinct;
#[codesnip::entry("static_range_inversions", include("BitSet"))]
mod static_range_inversions;
#[codesnip::entry("static_range_mode")]
mod static_range_mode;
#[codesnip::entry("stern_brocot_tree", include("URational"))]
mod stern_brocot_tree;
#[cfg_attr(nightly, codesnip::entry)]
mod syakutori;
#[codesnip::entry]
pub mod ternary_search;
#[codesnip::entry("ToddCoxeter", include("UnionFind"))]
mod todd_coxeter;
#[codesnip::entry("XorBasis", include("avx_helper", "discrete_steps"))]
mod xorbasis;
