//! string algorithms

use crate::algebra::{
    AbelianMonoid, Associative, Gf2_63, Magma, Mersenne61, Monoid, Ring, SemiRing, Unital,
};
use crate::data_structure::RangeMinimumQuery;
use crate::math::partial_fft;
use crate::tools::{Xorshift, advise_huge_pages};

#[codesnip::entry("Eertree")]
pub use self::eertree::{Eertree, PalindromeDeque};
#[codesnip::entry("KnuthMorrisPratt")]
pub use self::knuth_morris_pratt::KnuthMorrisPratt;
#[codesnip::entry("longest_common_substring")]
pub use self::longest_common_substring::{
    longest_common_substring, longest_common_substring_from_bytes,
};
#[codesnip::entry("lyndon_factorization")]
pub use self::lyndon::{lyndon_factorization, minimum_rotation};
#[codesnip::entry("manacher")]
pub use self::manacher::manacher;
#[codesnip::entry("number_of_substrings")]
pub use self::number_of_substrings::number_of_substrings_from_bytes;
#[codesnip::entry("PrefixSubstringLcs")]
pub use self::prefix_substring_lcs::PrefixSubstringLcs;
#[codesnip::entry("RollingHash")]
pub use self::rolling_hash::{
    Gf2_63x1, Gf2_63x2, Gf2_63x3, HashedConcatenateOperation, HashedGrid, HashedRangeChained,
    HashedRect, Mersenne61x1, Mersenne61x2, Mersenne61x3, RollingHasher,
};
#[codesnip::entry("run_enumerate")]
pub use self::run_enumerate::run_enumerate;
#[codesnip::entry("StringSearch")]
pub use self::string_search::{MultipleStringSearch, StringSearch};
#[codesnip::entry("SuffixArray")]
pub use self::suffix_array::SuffixArray;
#[codesnip::entry("SuffixAutomaton")]
pub use self::suffix_automaton::SuffixAutomaton;
#[codesnip::entry("SuffixTree")]
pub use self::suffix_tree::{MultipleSuffixTree, SuffixTree};
#[codesnip::entry("wildcard_pattern_matching")]
pub use self::wildcard_pattern_matching::wildcard_pattern_matching;
#[codesnip::entry("ZAlgorithm")]
pub use self::z_algorithm::Zarray;

#[codesnip::entry("Eertree", include("algebra"))]
mod eertree;
#[codesnip::entry("KnuthMorrisPratt")]
mod knuth_morris_pratt;
#[codesnip::entry("longest_common_substring", include("SuffixAutomaton"))]
mod longest_common_substring;
#[codesnip::entry("lyndon_factorization")]
mod lyndon;
#[codesnip::entry("manacher")]
mod manacher;
#[codesnip::entry("number_of_substrings", include("SuffixArray", "SuffixAutomaton"))]
mod number_of_substrings;
#[codesnip::entry("PrefixSubstringLcs")]
mod prefix_substring_lcs;
#[codesnip::entry(
    "RollingHash",
    include("Xorshift", "algebra", "ring", "Gf2_63", "Mersenne61", "_huge_pages")
)]
pub mod rolling_hash;
#[codesnip::entry("run_enumerate", include("StringSearch"))]
mod run_enumerate;
#[codesnip::entry("StringSearch", include("SuffixArray", "RangeMinimumQuery"))]
mod string_search;
#[codesnip::entry("SuffixArray", include("RangeMinimumQuery"))]
mod suffix_array;
#[codesnip::entry("SuffixAutomaton")]
mod suffix_automaton;
#[codesnip::entry("SuffixTree", include("SuffixArray"))]
mod suffix_tree;
#[codesnip::entry(include("_partial_fft", "_huge_pages", "avx_helper"))]
mod wildcard_pattern_matching;
#[codesnip::entry("ZAlgorithm")]
mod z_algorithm;
