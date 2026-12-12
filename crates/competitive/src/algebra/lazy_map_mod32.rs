use super::{
    AdditiveOperation, LazyMapAct, LazyMapMonoid, LazyMapMonoidWithKeyAct, LinearOperation, MInt,
    MIntBase, MIntConvert, MapAgg, MapMonoid, One, ReversibleMapMonoid,
};
use std::marker::PhantomData;

pub struct RangeSumRangeLinearMod32<T> {
    _marker: PhantomData<fn() -> T>,
}

impl<M> MapMonoid for RangeSumRangeLinearMod32<MInt<M>>
where
    M: MIntBase<Inner = u32> + MIntConvert<u64>,
{
    type Key = MInt<M>;
    type AggMonoid = (AdditiveOperation<MInt<M>>, AdditiveOperation<MInt<M>>);

    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        (*key, MInt::one())
    }

    fn agg_slice(keys: &[Self::Key]) -> MapAgg<Self> {
        // At most (2^32 - 1)^2 before each reduction.
        let sum = keys
            .chunks(u32::MAX as usize)
            .map(|chunk| MInt::from(chunk.iter().map(|x| x.inner() as u64).sum::<u64>()))
            .sum();
        (sum, MInt::from(keys.len() as u64))
    }
}

impl<M> ReversibleMapMonoid for RangeSumRangeLinearMod32<MInt<M>>
where
    M: MIntBase<Inner = u32> + MIntConvert<u64>,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}

impl<M> LazyMapMonoid for RangeSumRangeLinearMod32<MInt<M>>
where
    M: MIntBase<Inner = u32> + MIntConvert<u64>,
{
    type ActMonoid = LinearOperation<MInt<M>>;

    fn act_agg(&(sum, len): &MapAgg<Self>, &(a, b): &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        // For a modulus at most 2^31 both products together fit in u64.
        let sum = if M::get_mod() <= 1 << 31 {
            MInt::from(
                a.inner() as u64 * sum.inner() as u64 + b.inner() as u64 * len.inner() as u64,
            )
        } else {
            a * sum + b * len
        };
        Some((sum, len))
    }

    fn act_operate(&(a, b): &LazyMapAct<Self>, next: &LazyMapAct<Self>) -> LazyMapAct<Self> {
        (a * next.0, Self::act_key(&b, next))
    }
}

impl<M> LazyMapMonoidWithKeyAct for RangeSumRangeLinearMod32<MInt<M>>
where
    M: MIntBase<Inner = u32> + MIntConvert<u64>,
{
    fn act_key(key: &Self::Key, &(a, b): &LazyMapAct<Self>) -> Self::Key {
        MInt::from(a.inner() as u64 * key.inner() as u64 + b.inner() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{algebra::RangeSumRangeLinear, define_basic_mint32, define_basic_mintbase};
    use std::mem::swap;

    #[test]
    fn range_sum_range_linear_mod32() {
        define_basic_mint32!(
            [ModHalf, 2_147_483_648, Half],
            [ModAbove, 2_147_483_649, Above],
            [ModMax, 4_294_967_295, Max]
        );
        fn check<M>(x: MInt<M>)
        where
            M: MIntBase<Inner = u32> + MIntConvert<u64>,
        {
            let act = (x, x);
            let keys = [x, x, x];
            assert_eq!(
                RangeSumRangeLinearMod32::agg_slice(&keys),
                RangeSumRangeLinear::agg_slice(&keys)
            );
            let one = MInt::one();
            for (agg, next) in [(act, act), ((x, one), (one, one + one))] {
                assert_eq!(
                    RangeSumRangeLinearMod32::act_agg(&agg, &next),
                    RangeSumRangeLinear::act_agg(&agg, &next)
                );
                assert_eq!(
                    RangeSumRangeLinearMod32::act_operate(&act, &next),
                    RangeSumRangeLinear::act_operate(&act, &next)
                );
            }
        }
        check(Half::from(2_147_483_647u32));
        check(Above::from(2_147_483_648u32));
        check(Max::from(u32::MAX - 1));
    }
}
