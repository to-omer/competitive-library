#[codesnip::entry("AssociatedValue")]
pub use self::associated_value::AssociatedValue;
#[codesnip::entry("avx_helper")]
pub use self::avx_helper::{SimdBackend, avx512_supported, prefetch_block, simd_backend};
#[codesnip::entry("char_convert")]
pub use self::char_convert::{CharConvertTryFrom, CharConvertTryInto};
#[codesnip::entry("coding")]
pub use self::coding::{SerdeByteStr, unescape};
#[codesnip::entry("Comparator")]
pub use self::comparator::Comparator;
#[codesnip::entry("digit_sequence")]
pub use self::digit_sequence::ToDigitSequence;
#[codesnip::entry("fastio")]
pub use self::fast_print::{FastIterPrint, FastPrint};
#[codesnip::entry("fastio")]
pub use self::fastio::{BufferedInput, FastInput, FastOutput};
#[codesnip::entry("HugePageAllocator")]
pub use self::huge_page_allocator::HugePageAllocator;
#[codesnip::entry("_huge_pages")]
pub use self::huge_pages::advise_huge_pages;
#[codesnip::entry("IdGenerator")]
pub use self::id_generator::IdGenerator;
#[codesnip::entry("Increasing")]
pub use self::increasing::Increasing;
#[codesnip::entry("_iter_print")]
pub use self::iter_print::IterPrint;
#[codesnip::entry("IteratorExt")]
pub use self::iterator_ext::IteratorExt;
#[codesnip::entry("ord_tools")]
pub use self::ord_tools::PartialOrdExt;
#[codesnip::entry("PartialIgnoredOrd")]
pub use self::partial_ignored_ord::PartialIgnoredOrd;
#[codesnip::entry("random_generator")]
pub use self::random_generator::{
    NotEmptySegment, RandIter, RandRange, RandomSpec, Spec, WeightedSampler, WithEmptySegment,
    from_fn, spec,
};
#[codesnip::entry("scanner")]
pub use self::scanner::*;
#[codesnip::entry("TotalOrd")]
pub use self::totalord::{AsTotalOrd, TotalOrd};
#[codesnip::entry("Xorshift")]
pub use self::xorshift::Xorshift;

#[cfg_attr(nightly, codesnip::entry)]
mod array;
#[cfg_attr(nightly, codesnip::entry)]
mod assign_ops;
#[cfg_attr(nightly, codesnip::entry("AssociatedValue"))]
mod associated_value;
#[cfg_attr(nightly, codesnip::entry("avx_helper"))]
mod avx_helper;
#[cfg_attr(nightly, codesnip::entry)]
mod capture;
#[codesnip::entry("char_convert")]
mod char_convert;
#[codesnip::entry("coding")]
mod coding;
#[codesnip::entry("Comparator")]
pub mod comparator;
#[codesnip::entry("digit_sequence")]
mod digit_sequence;
#[codesnip::entry("fastio")]
mod fast_print;
#[codesnip::entry("fastio")]
mod fast_scanner;
#[codesnip::entry("fastio", include("_iter_print", "scanner", "_huge_pages"))]
mod fastio;
#[codesnip::entry("HugePageAllocator")]
mod huge_page_allocator;
#[codesnip::entry("_huge_pages")]
mod huge_pages;
#[codesnip::entry("IdGenerator")]
mod id_generator;
#[codesnip::entry("Increasing", include("fastio"))]
mod increasing;
#[cfg_attr(nightly, codesnip::entry)]
mod invariant;
#[cfg_attr(nightly, codesnip::entry("_iter_print"))]
mod iter_print;
#[cfg_attr(nightly, codesnip::entry("comprehension"))]
mod iterable;
#[codesnip::entry("IteratorExt")]
mod iterator_ext;
#[cfg_attr(
    nightly,
    codesnip::entry("main", inline, include("scanner", "_iter_print"))
)]
mod main;
#[cfg_attr(nightly, codesnip::entry)]
mod mlambda;
#[cfg_attr(nightly, codesnip::entry("ord_tools"))]
mod ord_tools;
#[codesnip::entry("PartialIgnoredOrd")]
mod partial_ignored_ord;
#[cfg_attr(nightly, codesnip::entry("random_generator", include("Xorshift")))]
mod random_generator;
#[cfg_attr(nightly, codesnip::entry("scanner", include("array")))]
mod scanner;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[cfg_attr(
    nightly,
    codesnip::entry("simd_opt_out", inline, include("avx_helper"))
)]
#[allow(unused_macros)]
mod simd_opt_out;
#[codesnip::entry("TotalOrd")]
mod totalord;
#[codesnip::entry("Xorshift")]
mod xorshift;

#[codesnip::entry("fast_main", include("main", "fastio"))]
#[codesnip::skip]
#[allow(dead_code)]
#[doc(hidden)]
enum FastMainSnippets {}

#[cfg(test)]
pub(crate) mod testutil;
