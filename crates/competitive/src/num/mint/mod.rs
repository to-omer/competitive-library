//! modint

#[cfg(target_arch = "x86_64")]
use crate::tools::{SimdBackend, advise_huge_pages, simd_backend};
use crate::{
    algebra::{DotProduct, ProductSum},
    num::{BarrettReduction, One, Zero},
    tools::{
        FastOutput, FastPrint, RandomSpec, Scan, ScanLayout, ScanSource, SerdeByteStr, Xorshift,
    },
};

#[codesnip::entry("MIntBase", include("scanner", "zero_one"))]
pub use mint_base::{MInt, MIntBase, MIntConvert};

#[codesnip::entry("MIntBase")]
mod mint_base;

#[cfg_attr(
    nightly,
    codesnip::entry("MInt", include("MIntBase", "BarrettReduction"))
)]
pub mod mint_basic;

#[codesnip::entry("montgomery", include("MIntBase"))]
pub mod montgomery;

#[codesnip::entry("MIntDotProduct")]
pub use mint_dot_product::MIntDotProduct;
#[cfg_attr(
    nightly,
    codesnip::entry(when("MInt", "MIntDotProduct"), include("simd_matrix", "avx_helper"))
)]
mod mint_basic_dot_product;
#[codesnip::entry("MIntDotProduct", when("MIntBase", "ring"))]
mod mint_dot_product;
#[codesnip::entry(
    when("montgomery", "MIntDotProduct"),
    include("simd_matrix", "montgomery_simd")
)]
mod montgomery_dot_product;
#[cfg(target_arch = "x86_64")]
#[codesnip::entry("montgomery_simd")]
pub mod montgomery_simd;

#[cfg(target_arch = "x86_64")]
#[codesnip::entry("simd_matrix", include("MIntBase", "_huge_pages"))]
mod simd_matrix;

#[codesnip::entry(when("MIntBase", "fastio"))]
impl<M> FastPrint for MInt<M>
where
    M: MIntBase<Inner: FastPrint>,
{
    #[inline]
    fn fast_print<W: std::io::Write>(&self, writer: &mut FastOutput<W>) {
        self.inner().fast_print(writer);
    }
    fn fast_print_words<W: std::io::Write>(
        values: &[Self],
        writer: &mut FastOutput<W>,
        sep: u8,
        trailing: bool,
    ) {
        let mut words = [std::mem::MaybeUninit::<M::Inner>::uninit(); 1024];
        for (idx, group) in values.chunks(words.len()).enumerate() {
            if !trailing && idx != 0 {
                writer.byte(sep);
            }
            for (slot, value) in words.iter_mut().zip(group) {
                slot.write(value.inner());
            }
            let slice = unsafe {
                std::slice::from_raw_parts(words.as_ptr().cast::<M::Inner>(), group.len())
            };
            M::Inner::fast_print_words(slice, writer, sep, trailing);
        }
    }
    #[inline]
    fn fast_print_iter<W: std::io::Write>(
        iter: impl Iterator<Item = impl std::borrow::Borrow<Self>>,
        writer: &mut FastOutput<W>,
        sep: u8,
        is_head: bool,
    ) {
        M::Inner::fast_print_iter(iter.map(|v| v.borrow().inner()), writer, sep, is_head);
    }
}

#[codesnip::entry(when("MIntBase", "coding"))]
impl<M> SerdeByteStr for MInt<M>
where
    M: MIntBase<Inner: SerdeByteStr>,
{
    fn serialize(&self, buf: &mut Vec<u8>) {
        self.inner().serialize(buf)
    }

    fn deserialize<I>(iter: &mut I) -> Self
    where
        I: Iterator<Item = u8>,
    {
        Self::new_unchecked(M::Inner::deserialize(iter))
    }
}

#[codesnip::entry(when("MIntBase", "random_generator"))]
mod random_spec {
    use super::*;
    use std::ops::{RangeFull, RangeTo};

    impl<M> RandomSpec<MInt<M>> for RangeFull
    where
        M: MIntBase,
        RangeTo<M::Inner>: RandomSpec<M::Inner>,
    {
        fn rand(&self, rng: &mut Xorshift) -> MInt<M> {
            MInt::<M>::new_unchecked(rng.random(..M::get_mod()))
        }
    }
}
