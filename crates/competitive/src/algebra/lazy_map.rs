use super::*;
use std::{
    marker::PhantomData,
    ops::{Add, Mul, Sub},
};

pub type LazyMapAct<L> = <<L as LazyMapMonoid>::ActMonoid as Magma>::T;

pub type LazyMapPush<T> = fn(&mut T, &mut [T; 2]);

pub trait LazyMapMonoid: MapMonoid {
    type ActMonoid: Monoid<T: PartialEq>;
    #[inline]
    fn is_act_unit(act: &LazyMapAct<Self>) -> bool {
        <Self::ActMonoid as Unital>::is_unit(act)
    }
    /// Returns `None` when descent is needed; must succeed on single-key aggregates.
    fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>>;

    /// When present, `try_act_agg` stores the pending action in the node.
    /// Push it into the two children and clear it in the parent. Padded aggregates must stay empty.
    /// `act_agg` must return a value with no pending action, even for the identity.
    const PUSH: Option<LazyMapPush<MapAgg<Self>>> = None;

    /// Returns false without changing the aggregate if descent is needed.
    #[inline]
    fn try_act_agg(x: &mut MapAgg<Self>, a: &LazyMapAct<Self>) -> bool {
        if let Some(y) = Self::act_agg(x, a) {
            *x = y;
            true
        } else {
            false
        }
    }

    #[inline]
    fn act_unit() -> LazyMapAct<Self> {
        <Self::ActMonoid as Unital>::unit()
    }
    #[inline]
    fn act_operate(x: &LazyMapAct<Self>, y: &LazyMapAct<Self>) -> LazyMapAct<Self> {
        <Self::ActMonoid as Magma>::operate(x, y)
    }
    #[inline]
    fn act_operate_assign(x: &mut LazyMapAct<Self>, y: &LazyMapAct<Self>) {
        *x = <Self::ActMonoid as Magma>::operate(x, y);
    }
}

pub trait LazyMapMonoidWithKeyAct: LazyMapMonoid {
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key;
}

pub struct EmptyActLazy<M> {
    _marker: PhantomData<fn() -> M>,
}
impl<M> MapMonoid for EmptyActLazy<M>
where
    M: Monoid,
{
    type Key = M::T;
    type AggMonoid = M;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        key.clone()
    }
    fn agg_operate_key(agg: &MapAgg<Self>, key: &Self::Key) -> MapAgg<Self> {
        M::operate(agg, key)
    }
}
impl<M> ReversibleMapMonoid for EmptyActLazy<M>
where
    M: AbelianMonoid,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<M> LazyMapMonoid for EmptyActLazy<M>
where
    M: Monoid,
{
    type ActMonoid = ();

    fn act_agg(x: &MapAgg<Self>, _a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(x.clone())
    }
}
impl<M> LazyMapMonoidWithKeyAct for EmptyActLazy<M>
where
    M: Monoid,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        EmptyAct::act(key, act)
    }
}

pub struct EmptyAggActLazy<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for EmptyAggActLazy<T> {
    type Key = T;
    type AggMonoid = ();
    fn single_agg(_key: &Self::Key) -> MapAgg<Self> {}
}
impl<T> ReversibleMapMonoid for EmptyAggActLazy<T> {
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for EmptyAggActLazy<T> {
    type ActMonoid = ();

    fn act_agg(_x: &MapAgg<Self>, _a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(())
    }
}
impl<T> LazyMapMonoidWithKeyAct for EmptyAggActLazy<T>
where
    T: Clone,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        EmptyAct::act(key, act)
    }
}

/// Uses the same action on individual keys and their products. It must distribute
/// over M. For range chmax and minimum use `MinOperation` with `FlattenAct<MaxOperation<T>>`.
pub struct FlattenLazy<M, A = FlattenAct<M>> {
    _marker: PhantomData<fn() -> (M, A)>,
}
impl<M, A> MapMonoid for FlattenLazy<M, A>
where
    M: Monoid,
{
    type Key = M::T;
    type AggMonoid = M;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        key.clone()
    }
    fn agg_operate_key(agg: &MapAgg<Self>, key: &Self::Key) -> MapAgg<Self> {
        M::operate(agg, key)
    }
}
impl<M, A> ReversibleMapMonoid for FlattenLazy<M, A>
where
    M: AbelianMonoid,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<M, A> LazyMapMonoid for FlattenLazy<M, A>
where
    M: Monoid,
    A: MonoidAct<Key = M::T, Act: PartialEq>,
{
    type ActMonoid = A::ActMonoid;

    fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(A::act(x, a))
    }
}
impl<M, A> LazyMapMonoidWithKeyAct for FlattenLazy<M, A>
where
    M: Monoid,
    A: MonoidAct<Key = M::T, Act: PartialEq>,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        A::act(key, act)
    }
}

/// With `from_vec`, use (value, weight) leaves for weighted addition.
/// Each update adds the increment times the weight to the value.
pub struct RangeSumRangeAdd<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeSumRangeAdd<T>
where
    T: Copy + Zero + One + Add<Output = T>,
{
    type Key = T;
    type AggMonoid = (AdditiveOperation<T>, AdditiveOperation<T>);
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        (*key, T::one())
    }
}
impl<T> ReversibleMapMonoid for RangeSumRangeAdd<T>
where
    T: Copy + Zero + One + Add<Output = T>,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeSumRangeAdd<T>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + PartialEq,
{
    type ActMonoid = AdditiveOperation<T>;

    fn act_agg(&(x, y): &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(if Self::is_act_unit(a) {
            (x, y)
        } else {
            let a = *a;
            (x + a * y, y)
        })
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeSumRangeAdd<T>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + PartialEq,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        FlattenAct::<Self::ActMonoid>::act(key, act)
    }
}

pub struct RangeSumRangeLinear<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeSumRangeLinear<T>
where
    T: Copy + Zero + One + Add<Output = T>,
{
    type Key = T;
    type AggMonoid = (AdditiveOperation<T>, AdditiveOperation<T>);
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        (*key, T::one())
    }
}
impl<T> ReversibleMapMonoid for RangeSumRangeLinear<T>
where
    T: Copy + Zero + One + Add<Output = T>,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeSumRangeLinear<T>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + PartialEq,
{
    type ActMonoid = LinearOperation<T>;

    fn act_agg(&(x, y): &MapAgg<Self>, &(a, b): &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some((a * x + b * y, y))
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeSumRangeLinear<T>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + PartialEq,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        LinearAct::act(key, act)
    }
}

pub struct RangePowerSumRangeLinear<T, const K: usize> {
    _marker: PhantomData<fn() -> T>,
}
impl<T, const K: usize> MapMonoid for RangePowerSumRangeLinear<T, K>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    type Key = T;
    type AggMonoid = ArrayOperation<AdditiveOperation<T>, K>;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        let mut power = T::one();
        std::array::from_fn(|k| {
            if k != 0 {
                power = power * *key;
            }
            power
        })
    }
}
impl<T, const K: usize> ReversibleMapMonoid for RangePowerSumRangeLinear<T, K>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T, const K: usize> LazyMapMonoid for RangePowerSumRangeLinear<T, K>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + PartialEq,
{
    type ActMonoid = LinearOperation<T>;

    fn act_agg(x: &MapAgg<Self>, &(a, b): &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        let mut coefficients = [T::one(); K];
        let mut result = *x;
        for k in 1..K {
            coefficients[k] = a * coefficients[k - 1];
            for j in (1..k).rev() {
                coefficients[j] = b * coefficients[j] + a * coefficients[j - 1];
            }
            coefficients[0] = b * coefficients[0];
            result[k] = coefficients[..=k]
                .iter()
                .zip(x)
                .fold(T::zero(), |sum, (&c, &p)| sum + c * p);
        }
        Some(result)
    }
}
impl<T, const K: usize> LazyMapMonoidWithKeyAct for RangePowerSumRangeLinear<T, K>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + PartialEq,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        LinearAct::act(key, act)
    }
}

pub struct RangeSumRangeUpdate<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeSumRangeUpdate<T>
where
    T: Copy + Zero + One + Add<Output = T>,
{
    type Key = T;
    type AggMonoid = (AdditiveOperation<T>, AdditiveOperation<T>);
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        (*key, T::one())
    }
}
impl<T> ReversibleMapMonoid for RangeSumRangeUpdate<T>
where
    T: Copy + Zero + One + Add<Output = T>,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeSumRangeUpdate<T>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + PartialEq,
{
    type ActMonoid = LastOperation<T>;

    fn act_agg(&(x, y): &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some((a.map(|a| a * y).unwrap_or(x), y))
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeSumRangeUpdate<T>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + PartialEq,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        UpdateAct::act(key, act)
    }
}

pub struct RangeProductRangeUpdate<M> {
    _marker: PhantomData<fn() -> M>,
}
impl<M> MapMonoid for RangeProductRangeUpdate<M>
where
    M: Monoid,
{
    type Key = M::T;
    type AggMonoid = (M, AdditiveOperation<usize>);
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        (key.clone(), 1)
    }
}
impl<M> LazyMapMonoid for RangeProductRangeUpdate<M>
where
    M: Monoid,
    M::T: PartialEq,
{
    type ActMonoid = LastOperation<M::T>;

    fn act_agg((value, len): &MapAgg<Self>, action: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some((
            action
                .as_ref()
                .map_or_else(|| value.clone(), |value| M::pow(value.clone(), *len)),
            *len,
        ))
    }
}
impl<M> LazyMapMonoidWithKeyAct for RangeProductRangeUpdate<M>
where
    M: Monoid,
    M::T: PartialEq,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        UpdateAct::act(key, act)
    }
}

pub struct RangeMaxRangeUpdate<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeMaxRangeUpdate<T>
where
    T: Clone + Ord + Bounded,
{
    type Key = T;
    type AggMonoid = MaxOperation<T>;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        key.clone()
    }
}
impl<T> ReversibleMapMonoid for RangeMaxRangeUpdate<T>
where
    T: Clone + Ord + Bounded,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeMaxRangeUpdate<T>
where
    T: Clone + PartialEq + Ord + Bounded,
{
    type ActMonoid = LastOperation<T>;

    fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(a.as_ref().unwrap_or(x).clone())
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeMaxRangeUpdate<T>
where
    T: Clone + PartialEq + Ord + Bounded,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        UpdateAct::act(key, act)
    }
}

pub struct RangeMinRangeUpdate<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeMinRangeUpdate<T>
where
    T: Clone + Ord + Bounded,
{
    type Key = T;
    type AggMonoid = MinOperation<T>;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        key.clone()
    }
}
impl<T> ReversibleMapMonoid for RangeMinRangeUpdate<T>
where
    T: Clone + Ord + Bounded,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeMinRangeUpdate<T>
where
    T: Clone + PartialEq + Ord + Bounded,
{
    type ActMonoid = LastOperation<T>;

    fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(a.as_ref().unwrap_or(x).clone())
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeMinRangeUpdate<T>
where
    T: Clone + PartialEq + Ord + Bounded,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        UpdateAct::act(key, act)
    }
}

pub struct RangeMaxRangeAdd<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeMaxRangeAdd<T>
where
    T: Clone + Ord + Bounded,
{
    type Key = T;
    type AggMonoid = MaxOperation<T>;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        key.clone()
    }
}
impl<T> ReversibleMapMonoid for RangeMaxRangeAdd<T>
where
    T: Clone + Ord + Bounded,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeMaxRangeAdd<T>
where
    T: Clone + Ord + Bounded + Zero + Add<Output = T>,
{
    type ActMonoid = AdditiveOperation<T>;

    fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(if Self::is_act_unit(a) {
            x.clone()
        } else {
            x.clone() + a.clone()
        })
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeMaxRangeAdd<T>
where
    T: Clone + Ord + Bounded + Zero + Add<Output = T>,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        FlattenAct::<Self::ActMonoid>::act(key, act)
    }
}

pub struct RangeMinRangeAdd<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeMinRangeAdd<T>
where
    T: Clone + Ord + Bounded,
{
    type Key = T;
    type AggMonoid = MinOperation<T>;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        key.clone()
    }
}
impl<T> ReversibleMapMonoid for RangeMinRangeAdd<T>
where
    T: Clone + Ord + Bounded,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeMinRangeAdd<T>
where
    T: Clone + Ord + Bounded + Zero + Add<Output = T>,
{
    type ActMonoid = AdditiveOperation<T>;

    fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(if Self::is_act_unit(a) {
            x.clone()
        } else {
            x.clone() + a.clone()
        })
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeMinRangeAdd<T>
where
    T: Clone + Ord + Bounded + Zero + Add<Output = T>,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        FlattenAct::<Self::ActMonoid>::act(key, act)
    }
}

pub struct RangeMinCountRangeAdd<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeMinCountRangeAdd<T>
where
    T: Clone + Ord + Bounded,
{
    type Key = T;
    type AggMonoid = CountingOperation<MinOperation<T>>;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        (key.clone(), 1)
    }
}
impl<T> ReversibleMapMonoid for RangeMinCountRangeAdd<T>
where
    T: Clone + Ord + Bounded,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeMinCountRangeAdd<T>
where
    T: Clone + Ord + Bounded + Zero + Add<Output = T>,
{
    type ActMonoid = AdditiveOperation<T>;

    fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        Some(if x.1 == 0 {
            x.clone()
        } else {
            (x.0.clone() + a.clone(), x.1)
        })
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeMinCountRangeAdd<T>
where
    T: Clone + Ord + Bounded + Zero + Add<Output = T>,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        FlattenAct::<Self::ActMonoid>::act(key, act)
    }
}

/// Supply `MinOperation<(T, I)>` for minima or `MaxOperation<(T, Reverse<I>)>`
/// for maxima to break ties by the smallest index. Reserve the index of
/// the monoid identity for empty intervals.
pub struct RangeArgExtremumRangeAdd<M> {
    _marker: PhantomData<fn() -> M>,
}
impl<M> MapMonoid for RangeArgExtremumRangeAdd<M>
where
    M: Monoid,
{
    type Key = M::T;
    type AggMonoid = M;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        key.clone()
    }
}
impl<M> ReversibleMapMonoid for RangeArgExtremumRangeAdd<M>
where
    M: AbelianMonoid,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<M, T, I> LazyMapMonoid for RangeArgExtremumRangeAdd<M>
where
    M: Monoid<T = (T, I)>,
    T: Copy + PartialEq + Zero + Add<Output = T>,
    I: Copy + PartialEq,
{
    type ActMonoid = AdditiveOperation<T>;
    fn act_agg(x: &MapAgg<Self>, a: &T) -> Option<MapAgg<Self>> {
        Some(if x.1 == M::unit().1 {
            *x
        } else {
            Self::act_key(x, a)
        })
    }
}
impl<M, T, I> LazyMapMonoidWithKeyAct for RangeArgExtremumRangeAdd<M>
where
    M: Monoid<T = (T, I)>,
    T: Copy + PartialEq + Zero + Add<Output = T>,
    I: Copy + PartialEq,
{
    fn act_key(&(x, i): &(T, I), &a: &T) -> (T, I) {
        (x + a, i)
    }
}

pub struct RangeMinMaxRangeAdd<T> {
    _marker: PhantomData<fn() -> T>,
}
impl<T> MapMonoid for RangeMinMaxRangeAdd<T>
where
    T: Copy + Ord + Bounded,
{
    type Key = T;
    type AggMonoid = (MinOperation<T>, MaxOperation<T>);
    fn single_agg(&x: &T) -> (T, T) {
        (x, x)
    }
}
impl<T> ReversibleMapMonoid for RangeMinMaxRangeAdd<T>
where
    T: Copy + Ord + Bounded,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeMinMaxRangeAdd<T>
where
    T: Copy + Ord + Bounded + Zero + Add<Output = T>,
{
    type ActMonoid = AdditiveOperation<T>;
    fn act_agg(&(lo, hi): &(T, T), &a: &T) -> Option<(T, T)> {
        Some(if lo > hi { (lo, hi) } else { (lo + a, hi + a) })
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeMinMaxRangeAdd<T>
where
    T: Copy + Ord + Bounded + Zero + Add<Output = T>,
{
    fn act_key(&x: &T, &a: &T) -> T {
        x + a
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeAddUpdate<T> {
    Update(T),
    Add(T),
}
impl<T> From<T> for RangeAddUpdate<T> {
    fn from(x: T) -> Self {
        Self::Add(x)
    }
}
impl<T> From<Option<T>> for RangeAddUpdate<T>
where
    T: Zero,
{
    fn from(x: Option<T>) -> Self {
        x.map_or_else(|| Self::Add(T::zero()), Self::Update)
    }
}
impl<T> Magma for RangeAddUpdate<T>
where
    T: Copy + Add<Output = T>,
{
    type T = Self;
    fn operate(x: &Self, y: &Self) -> Self {
        if let Self::Add(a) = *y {
            match *x {
                Self::Add(v) => Self::Add(v + a),
                Self::Update(v) => Self::Update(v + a),
            }
        } else {
            *y
        }
    }
}
impl<T> Associative for RangeAddUpdate<T> where T: Copy + Add<Output = T> {}
impl<T> Unital for RangeAddUpdate<T>
where
    T: Copy + Zero + Add<Output = T>,
{
    fn unit() -> Self {
        Self::Add(T::zero())
    }
}

/// Aggregates (sum, extremum, length). Use MinOperation or MaxOperation for M.
/// Only the default `RangeAddUpdate<T>` (both operations), `AdditiveOperation<T>`
/// (addition) and `LastOperation<T>` (assignment) are valid choices for A.
pub struct RangeSumExtremumRangeAddUpdate<M, A = RangeAddUpdate<<M as Magma>::T>> {
    _marker: PhantomData<fn() -> (M, A)>,
}
impl<M, A, T> MapMonoid for RangeSumExtremumRangeAddUpdate<M, A>
where
    M: Monoid<T = T>,
    T: Copy + Zero + One + Add<Output = T>,
{
    type Key = T;
    type AggMonoid = (AdditiveOperation<T>, M, AdditiveOperation<T>);
    fn single_agg(&x: &T) -> (T, T, T) {
        (x, x, T::one())
    }
}
impl<M, A, T> ReversibleMapMonoid for RangeSumExtremumRangeAddUpdate<M, A>
where
    M: AbelianMonoid<T = T>,
    T: Copy + Zero + One + Add<Output = T>,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<M, A, T> LazyMapMonoid for RangeSumExtremumRangeAddUpdate<M, A>
where
    M: Monoid<T = T>,
    A: Monoid<T: Copy + PartialEq + Into<RangeAddUpdate<T>>>,
    T: Copy + PartialEq + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    type ActMonoid = A;
    fn act_agg(&(sum, v, n): &(T, T, T), a: &LazyMapAct<Self>) -> Option<(T, T, T)> {
        Some(if n.is_zero() {
            (sum, v, n)
        } else {
            match (*a).into() {
                RangeAddUpdate::Add(x) => (sum + x * n, v + x, n),
                RangeAddUpdate::Update(x) => (x * n, x, n),
            }
        })
    }
}
impl<M, A, T> LazyMapMonoidWithKeyAct for RangeSumExtremumRangeAddUpdate<M, A>
where
    M: Monoid<T = T>,
    A: Monoid<T: Copy + PartialEq + Into<RangeAddUpdate<T>>>,
    T: Copy + PartialEq + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    fn act_key(&v: &T, a: &LazyMapAct<Self>) -> T {
        match (*a).into() {
            RangeAddUpdate::Add(x) => v + x,
            RangeAddUpdate::Update(x) => x,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeChminChmaxAdd<T> {
    lb: T,
    ub: T,
    bias: T,
}
impl<T> RangeChminChmaxAdd<T>
where
    T: Zero + Bounded,
{
    pub fn chmin(x: T) -> Self {
        Self {
            lb: T::minimum(),
            ub: x,
            bias: T::zero(),
        }
    }
    pub fn chmax(x: T) -> Self {
        Self {
            lb: x,
            ub: T::maximum(),
            bias: T::zero(),
        }
    }
    pub fn add(x: T) -> Self
    where
        T: Copy + Ord + Add<Output = T>,
    {
        Self {
            lb: T::minimum() + x.max(T::zero()),
            ub: T::maximum() + x.min(T::zero()),
            bias: x,
        }
    }
}
impl<T> Magma for RangeChminChmaxAdd<T>
where
    T: Copy + Zero + Ord + Bounded + Add<Output = T> + Sub<Output = T>,
{
    type T = Self;
    fn operate(x: &Self::T, y: &Self::T) -> Self::T {
        Self {
            lb: Self::act(&x.lb, y),
            ub: Self::act(&x.ub, y),
            bias: x.bias + y.bias,
        }
    }
}
impl<T> Associative for RangeChminChmaxAdd<T> where
    T: Copy + Zero + Ord + Bounded + Add<Output = T> + Sub<Output = T>
{
}
impl<T> Unital for RangeChminChmaxAdd<T>
where
    T: Copy + Zero + Ord + Bounded + Add<Output = T> + Sub<Output = T>,
{
    fn unit() -> Self::T {
        Self {
            lb: T::minimum(),
            ub: T::maximum(),
            bias: T::zero(),
        }
    }
}

/// Range sums with chmin, chmax and addition. Sums, products with counts,
/// differences and accumulated additions must fit in T.
#[derive(Debug, Clone, Eq)]
pub struct RangeSumRangeChminChmaxAdd<T> {
    pub min: T,
    pub max: T,
    min2: T,
    max2: T,
    pub sum: T,
    size: T,
    n_min: T,
    n_max: T,
    add: T,
}

impl<T> PartialEq for RangeSumRangeChminChmaxAdd<T>
where
    T: PartialEq,
{
    fn eq(&self, other: &Self) -> bool {
        // The pending addition is part of the propagation state only.
        self.min == other.min
            && self.max == other.max
            && self.min2 == other.min2
            && self.max2 == other.max2
            && self.sum == other.sum
            && self.size == other.size
            && self.n_min == other.n_min
            && self.n_max == other.n_max
    }
}

impl<T> RangeSumRangeChminChmaxAdd<T>
where
    T: Copy
        + Zero
        + One
        + Ord
        + Bounded
        + Add<Output = T>
        + Sub<Output = T>
        + Mul<Output = T>
        + PartialEq,
{
    pub fn single(key: T, size: T) -> Self {
        Self {
            min: key,
            max: key,
            min2: T::maximum(),
            max2: T::minimum(),
            sum: key * size,
            size,
            n_min: size,
            n_max: size,
            add: T::zero(),
        }
    }

    #[inline]
    fn shift(&mut self, x: T) {
        self.sum = self.sum + self.size * x;
        if self.min != self.max {
            self.min2 = self.min2 + x;
            self.max2 = self.max2 + x;
            self.add = self.add + x;
        }
        self.min = self.min + x;
        self.max = self.max + x;
    }

    #[inline]
    fn lower(&mut self, x: T) {
        self.sum = self.sum - (self.max - x) * self.n_max;
        if self.min == self.max {
            self.min = x;
        } else if self.min2 == self.max {
            self.min2 = x;
        }
        self.max = x;
    }

    #[inline]
    fn raise(&mut self, x: T) {
        self.sum = self.sum + (x - self.min) * self.n_min;
        if self.max == self.min {
            self.max = x;
        } else if self.max2 == self.min {
            self.max2 = x;
        }
        self.min = x;
    }
}
impl<T> Magma for RangeSumRangeChminChmaxAdd<T>
where
    T: Copy
        + Zero
        + One
        + Ord
        + Bounded
        + Add<Output = T>
        + Sub<Output = T>
        + Mul<Output = T>
        + PartialEq,
{
    type T = Self;
    #[inline]
    fn operate(a: &Self::T, b: &Self::T) -> Self::T {
        let (min, min2, n_min) = if a.min < b.min {
            (a.min, a.min2.min(b.min), a.n_min)
        } else if b.min < a.min {
            (b.min, b.min2.min(a.min), b.n_min)
        } else {
            (a.min, a.min2.min(b.min2), a.n_min + b.n_min)
        };
        let (max, max2, n_max) = if a.max > b.max {
            (a.max, a.max2.max(b.max), a.n_max)
        } else if b.max > a.max {
            (b.max, b.max2.max(a.max), b.n_max)
        } else {
            (a.max, a.max2.max(b.max2), a.n_max + b.n_max)
        };
        Self {
            min,
            max,
            min2,
            max2,
            n_min,
            n_max,
            sum: a.sum + b.sum,
            size: a.size + b.size,
            add: T::zero(),
        }
    }
}
impl<T> Associative for RangeSumRangeChminChmaxAdd<T> where
    T: Copy
        + Zero
        + One
        + Ord
        + Bounded
        + Add<Output = T>
        + Sub<Output = T>
        + Mul<Output = T>
        + PartialEq
{
}
impl<T> Unital for RangeSumRangeChminChmaxAdd<T>
where
    T: Copy
        + Zero
        + One
        + Ord
        + Bounded
        + Add<Output = T>
        + Sub<Output = T>
        + Mul<Output = T>
        + PartialEq,
{
    fn unit() -> Self::T {
        Self {
            min: T::maximum(),
            max: T::minimum(),
            min2: T::maximum(),
            max2: T::minimum(),
            sum: T::zero(),
            size: T::zero(),
            n_min: T::zero(),
            n_max: T::zero(),
            add: T::zero(),
        }
    }
}

impl<T> MonoidAct for RangeChminChmaxAdd<T>
where
    T: Copy + Zero + Ord + Bounded + Add<Output = T> + Sub<Output = T>,
{
    type Key = T;
    type Act = RangeChminChmaxAdd<T>;
    type ActMonoid = RangeChminChmaxAdd<T>;
    fn act(x: &Self::Key, a: &Self::Act) -> Self::Key {
        // Bounds can be the type extrema even if every stored value fits.
        let value = if T::ADD_SATURATES {
            *x
        } else {
            let lo = T::minimum() - a.bias.min(T::zero());
            let hi = T::maximum() - a.bias.max(T::zero());
            (*x).max(lo).min(hi)
        };
        (value + a.bias).max(a.lb).min(a.ub)
    }
}

impl<T> MapMonoid for RangeSumRangeChminChmaxAdd<T>
where
    T: Copy
        + Zero
        + One
        + Ord
        + Bounded
        + Add<Output = T>
        + Sub<Output = T>
        + Mul<Output = T>
        + PartialEq,
{
    type Key = T;
    type AggMonoid = Self;
    fn single_agg(&key: &Self::Key) -> MapAgg<Self> {
        Self::single(key, T::one())
    }
}
impl<T> ReversibleMapMonoid for RangeSumRangeChminChmaxAdd<T>
where
    T: Copy
        + Zero
        + One
        + Ord
        + Bounded
        + Add<Output = T>
        + Sub<Output = T>
        + Mul<Output = T>
        + PartialEq,
{
    fn toggle(_: &mut MapAgg<Self>) {}
}
impl<T> LazyMapMonoid for RangeSumRangeChminChmaxAdd<T>
where
    T: Copy
        + Zero
        + One
        + Ord
        + Bounded
        + Add<Output = T>
        + Sub<Output = T>
        + Mul<Output = T>
        + PartialEq,
{
    type ActMonoid = RangeChminChmaxAdd<T>;

    #[inline]
    fn act_agg(x: &MapAgg<Self>, a: &LazyMapAct<Self>) -> Option<MapAgg<Self>> {
        let mut value = x.clone();
        if !Self::try_act_agg(&mut value, a) {
            return None;
        }
        value.add = T::zero();
        Some(value)
    }

    const PUSH: Option<LazyMapPush<Self>> = Some(|parent, children| {
        // The extrema encode all pending clamps after addition.
        let add = std::mem::replace(&mut parent.add, T::zero());
        if parent.min == parent.max {
            for x in children {
                if !x.size.is_zero() {
                    *x = Self::single(parent.min, x.size);
                }
            }
            return;
        }
        // Distinct extrema have preimages before addition. Clamp first so
        // shifting an old extremum outside the new bounds cannot overflow.
        let min = parent.min - add;
        let max = parent.max - add;
        for x in &mut *children {
            if x.max > max {
                x.lower(max);
            }
            if x.min < min {
                x.raise(min);
            }
        }
        if !add.is_zero() {
            for x in children {
                if !x.size.is_zero() {
                    x.shift(add);
                }
            }
        }
    });

    #[inline]
    fn try_act_agg(x: &mut MapAgg<Self>, a: &LazyMapAct<Self>) -> bool {
        if x.size.is_zero() {
            return true;
        }
        if !a.bias.is_zero() {
            if *a == RangeChminChmaxAdd::add(a.bias) {
                x.shift(a.bias);
                return true;
            }
            if x.min == x.max {
                *x = Self::single(RangeChminChmaxAdd::act(&x.min, a), x.size);
                return true;
            }
            let min = RangeChminChmaxAdd::act(&x.min, a);
            let max = RangeChminChmaxAdd::act(&x.max, a);
            if min == max {
                *x = Self::single(min, x.size);
                return true;
            }
            if x.min2 == x.max {
                x.min = min;
                x.max2 = min;
                x.max = max;
                x.min2 = max;
                x.add = x.add + a.bias;
                x.sum = min * x.n_min + max * x.n_max;
                return true;
            }
            let min2 = x.min2 + a.bias;
            let max2 = x.max2 + a.bias;
            if min >= min2 || max <= max2 {
                return false;
            }
            let middle = x.sum - x.min * x.n_min - x.max * x.n_max;
            x.sum = middle + a.bias * (x.size - x.n_min - x.n_max) + min * x.n_min + max * x.n_max;
            x.min = min;
            x.max = max;
            x.min2 = min2;
            x.max2 = max2;
            x.add = x.add + a.bias;
            return true;
        }
        if x.max <= a.ub && x.min >= a.lb {
            return true;
        }
        if a.ub <= x.min || a.lb >= x.max || a.lb == a.ub {
            *x = Self::single(x.min.max(a.lb).min(a.ub), x.size);
            return true;
        }
        if a.ub <= x.max2 || a.lb >= x.min2 {
            return false;
        }
        if x.max > a.ub {
            x.lower(a.ub);
        }
        if x.min < a.lb {
            x.raise(a.lb);
        }
        true
    }
}

impl<T> LazyMapMonoidWithKeyAct for RangeSumRangeChminChmaxAdd<T>
where
    T: Copy
        + Zero
        + One
        + Ord
        + Bounded
        + Add<Output = T>
        + Sub<Output = T>
        + Mul<Output = T>
        + PartialEq,
{
    fn act_key(key: &Self::Key, act: &LazyMapAct<Self>) -> Self::Key {
        RangeChminChmaxAdd::act(key, act)
    }
}

/// Four values per aggregate for chmin alone. Use RangeSumRangeChminChmaxAdd
/// if chmax or addition is also needed. Sums, counts, differences and their
/// products must fit in T.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeSumRangeChmin<T> {
    pub sum: T,
    pub max: T,
    // Equal to max iff all keys are equal.
    second: T,
    count: T,
}

impl<T> Magma for RangeSumRangeChmin<T>
where
    T: Copy + Ord + Zero + Add<Output = T>,
{
    type T = Self;
    #[inline]
    fn operate(a: &Self, b: &Self) -> Self {
        if a.count.is_zero() {
            return *b;
        }
        if b.count.is_zero() {
            return *a;
        }
        let sum = a.sum + b.sum;
        if a.max == b.max {
            let second = if a.second == a.max {
                b.second
            } else if b.second == b.max {
                a.second
            } else {
                a.second.max(b.second)
            };
            Self {
                sum,
                max: a.max,
                second,
                count: a.count + b.count,
            }
        } else {
            let (hi, lo) = if a.max > b.max { (a, b) } else { (b, a) };
            let second = if hi.second == hi.max {
                lo.max
            } else {
                hi.second.max(lo.max)
            };
            Self {
                sum,
                max: hi.max,
                second,
                count: hi.count,
            }
        }
    }
}
impl<T> Associative for RangeSumRangeChmin<T> where T: Copy + Ord + Zero + Add<Output = T> {}
impl<T> Unital for RangeSumRangeChmin<T>
where
    T: Copy + Ord + Zero + Bounded + Add<Output = T>,
{
    fn unit() -> Self {
        Self {
            sum: T::zero(),
            max: T::minimum(),
            second: T::minimum(),
            count: T::zero(),
        }
    }
}
impl<T> MapMonoid for RangeSumRangeChmin<T>
where
    T: Copy + Ord + Zero + One + Bounded + Add<Output = T>,
{
    type Key = T;
    type AggMonoid = Self;
    fn single_agg(&x: &T) -> Self {
        Self {
            sum: x,
            max: x,
            second: x,
            count: T::one(),
        }
    }
}
impl<T> ReversibleMapMonoid for RangeSumRangeChmin<T>
where
    T: Copy + Ord + Zero + One + Bounded + Add<Output = T>,
{
    fn toggle(_: &mut Self) {}
}
impl<T> LazyMapMonoid for RangeSumRangeChmin<T>
where
    T: Copy + Ord + Zero + One + Bounded + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    type ActMonoid = MinOperation<T>;
    fn act_agg(x: &Self, a: &T) -> Option<Self> {
        let mut v = *x;
        Self::try_act_agg(&mut v, a).then_some(v)
    }

    const PUSH: Option<LazyMapPush<Self>> = Some(|parent, children| {
        for child in children {
            if child.max > parent.max {
                child.lower(parent.max);
            }
        }
    });

    #[inline]
    fn try_act_agg(x: &mut Self, &a: &T) -> bool {
        if x.max > a {
            if x.second != x.max && a <= x.second {
                return false;
            }
            x.lower(a);
        }
        true
    }
}
impl<T> LazyMapMonoidWithKeyAct for RangeSumRangeChmin<T>
where
    T: Copy + Ord + Zero + One + Bounded + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    fn act_key(&x: &T, &a: &T) -> T {
        x.min(a)
    }
}
impl<T> RangeSumRangeChmin<T>
where
    T: Copy + PartialEq + Sub<Output = T> + Mul<Output = T>,
{
    #[inline]
    fn lower(&mut self, a: T) {
        if self.max == self.second {
            self.second = a;
        }
        self.sum = self.sum - (self.max - a) * self.count;
        self.max = a;
    }
}

#[cfg(kani)]
mod verification {
    use super::*;
    use crate::num::Saturating;

    #[kani::proof]
    fn proof_clamp_add_constructors() {
        let key: i64 = kani::any();
        let value: i64 = kani::any();
        type M = RangeChminChmaxAdd<Saturating<i64>>;
        type I = RangeChminChmaxAdd<i64>;
        kani::assert(
            I::act(&key, &I::chmin(value)) == key.min(value)
                && I::act(&key, &I::chmax(value)) == key.max(value)
                && I::act(&key, &I::add(value)) == key.saturating_add(value),
            "The plain i64 action handles both extrema, including overflow of a shifted bound",
        );
        kani::assert(
            M::act(&Saturating(key), &M::chmin(Saturating(value))).0 == key.min(value)
                && M::act(&Saturating(key), &M::chmax(Saturating(value))).0 == key.max(value)
                && M::act(&Saturating(key), &M::add(Saturating(value))).0
                    == key.saturating_add(value),
            "For all i64 keys and update values, chmin, chmax and add construct the corresponding clamp or saturating addition",
        );
        kani::assert(
            M::act(&Saturating(key), &<M as Unital>::unit()).0 == key,
            "The identity clamp/add action preserves every i64 key",
        );
        kani::cover!(key == i64::MAX && value == 1);
        kani::cover!(key == i64::MIN && value == -1);
    }

    #[kani::proof]
    fn proof_clamp_add_composition() {
        let key: i64 = kani::any();
        let bounds: [i64; 4] = kani::any();
        let biases: [i64; 2] = kani::any();
        kani::assume(i64::try_from(biases[0] as i128 + biases[1] as i128).is_ok());
        let a = RangeChminChmaxAdd {
            lb: Saturating(bounds[0].min(bounds[1])),
            ub: Saturating(bounds[0].max(bounds[1])),
            bias: Saturating(biases[0]),
        };
        let b = RangeChminChmaxAdd {
            lb: Saturating(bounds[2].min(bounds[3])),
            ub: Saturating(bounds[2].max(bounds[3])),
            bias: Saturating(biases[1]),
        };
        let sequential = key
            .saturating_add(biases[0])
            .clamp(a.lb.0, a.ub.0)
            .saturating_add(biases[1])
            .clamp(b.lb.0, b.ub.0);
        let composed = <RangeChminChmaxAdd<_> as Magma>::operate(&a, &b);
        kani::assert(
            RangeChminChmaxAdd::act(&Saturating(key), &composed).0 == sequential,
            "For every i64 key and two ordered clamp intervals with arbitrary i64 biases whose sum fits i64, composition agrees with sequential saturating actions",
        );
        let plain = |a: RangeChminChmaxAdd<Saturating<i64>>| RangeChminChmaxAdd {
            lb: a.lb.0,
            ub: a.ub.0,
            bias: a.bias.0,
        };
        let composed = <RangeChminChmaxAdd<_> as Magma>::operate(&plain(a), &plain(b));
        kani::assert(
            RangeChminChmaxAdd::act(&key, &composed) == sequential,
            "Plain i64 composition agrees with sequential saturation when the sum of biases fits",
        );
        kani::cover!(key == i64::MIN && biases[0] < 0 && biases[1] > 0);
        kani::cover!(bounds[0] == bounds[1]);
        kani::cover!(
            key == 0
                && biases == [-(1 << 62), 0]
                && bounds == [i64::MIN, i64::MAX - (1 << 62), 1 << 62, i64::MAX]
        );
        kani::cover!(
            key == i64::MAX
                && biases == [1, -1]
                && bounds == [i64::MIN + 1, i64::MAX, i64::MIN, i64::MAX - 1]
        );
    }

    macro_rules! proof_extremum_update {
        ($name:ident, $map:ty) => {
            #[kani::proof]
            fn $name() {
                type M = $map;
                let x: i64 = kani::any();
                let y: i64 = kani::any();
                let a: Option<i64> = kani::any();
                let b: Option<i64> = kani::any();
                let mapped_x = M::act_agg(&x, &a).unwrap();
                let mapped_y = M::act_agg(&y, &a).unwrap();
                kani::assert(
                    M::act_agg(&x, &M::act_unit()) == Some(x),
                    "For every i64 extremum aggregate, the identity update preserves its value",
                );
                kani::assert(
                    M::act_agg(&M::agg_operate(&x, &y), &a)
                        == Some(M::agg_operate(&mapped_x, &mapped_y)),
                    "For all nonempty i64 extrema aggregates and optional assignments, updating after merging equals merging after updating",
                );
                let expected = Some(b.or(a).unwrap_or(x));
                kani::assert(
                    M::act_agg(&mapped_x, &b) == expected
                        && M::act_agg(&x, &M::act_operate(&a, &b)) == expected,
                    "For every i64 aggregate and pair of optional assignments, composition applies them in order and the last present assignment wins",
                );
                kani::assert(
                    M::act_agg(&M::single_agg(&x), &a)
                        == Some(M::single_agg(&M::act_key(&x, &a))),
                    "For every i64 key and optional assignment, updating its singleton aggregate agrees with updating the key",
                );
                kani::cover!(a.is_none());
                kani::cover!(a.is_some() && b.is_some() && a != b);
            }
        };
    }

    proof_extremum_update!(proof_min_update, RangeMinRangeUpdate<i64>);
    proof_extremum_update!(proof_max_update, RangeMaxRangeUpdate<i64>);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data_structure::LazySegmentTree,
        num::mint_basic::MInt998244353 as M,
        tools::{
            WithEmptySegment, Xorshift,
            testutil::{exhaustive_sequences, sequence_cases},
        },
    };
    use std::num::Wrapping;

    fn check_mapping<const K: usize>() {
        type W = Wrapping<u64>;
        let mut rng = Xorshift::default();
        let inputs =
            exhaustive_sequences(-2i64..=2, 0..=3).chain(sequence_cases(&mut rng, -8..=8, 0..=65));
        for values in inputs {
            let leaves: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(i, &x)| (Wrapping(x as u64), Wrapping([0, 1, u64::MAX, 2][i % 4])))
                .collect();
            let agg: [W; K] = std::array::from_fn(|k| {
                leaves
                    .iter()
                    .map(|&(x, w)| w * Wrapping(x.0.wrapping_pow(k as u32)))
                    .sum()
            });
            assert_eq!(
                RangePowerSumRangeLinear::act_agg(&agg, &(W::one(), W::zero())),
                Some(agg)
            );
            for a in -2i64..=2 {
                for b in -2i64..=2 {
                    let act = (Wrapping(a as u64), Wrapping(b as u64));
                    let mapped = RangePowerSumRangeLinear::act_agg(&agg, &act).unwrap();
                    let expected: [W; K] = std::array::from_fn(|k| {
                        leaves
                            .iter()
                            .map(|&(x, w)| {
                                w * Wrapping((act.0 * x + act.1).0.wrapping_pow(k as u32))
                            })
                            .sum()
                    });
                    assert_eq!(mapped, expected);
                    for &(key, _) in &leaves {
                        let leaf = RangePowerSumRangeLinear::<W, K>::single_agg(&key);
                        let updated = RangePowerSumRangeLinear::<W, K>::act_key(&key, &act);
                        assert_eq!(
                            RangePowerSumRangeLinear::act_agg(&leaf, &act),
                            Some(RangePowerSumRangeLinear::single_agg(&updated))
                        );
                    }
                    for c in -2i64..=2 {
                        let next = (Wrapping(c as u64), Wrapping(3));
                        let composed = RangePowerSumRangeLinear::<W, K>::act_operate(&act, &next);
                        assert_eq!(
                            RangePowerSumRangeLinear::act_agg(&mapped, &next),
                            RangePowerSumRangeLinear::act_agg(&agg, &composed)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_power_sum_mapping() {
        check_mapping::<0>();
        check_mapping::<1>();
        check_mapping::<2>();
        check_mapping::<5>();
        check_mapping::<8>();
    }

    #[test]
    fn test_power_sum_range_updates() {
        let mut rng = Xorshift::default();
        let inputs: Vec<_> = sequence_cases(&mut rng, -100i64..=100, 0..=257).collect();
        for input in inputs {
            let mut values: Vec<_> = input.into_iter().map(M::from).collect();
            let n = values.len();
            let mut seg = LazySegmentTree::<RangePowerSumRangeLinear<M, 5>>::from_keys(
                values.iter().copied(),
            );
            for step in 0..128 {
                let (l, r) = match step % 8 {
                    0 | 1 => (0, n),
                    2 => (n, n),
                    3 => (0, n.min(1)),
                    _ => {
                        let a = rng.random(0..=n);
                        let b = rng.random(0..=n);
                        (a.min(b), a.max(b))
                    }
                };
                let act = match step % 6 {
                    0 => (M::from(2), M::from(3)),
                    1 => (M::from(3), M::from(4)),
                    2 => (M::zero(), rng.random(..)),
                    3 => (M::one(), rng.random(..)),
                    4 => (rng.random(..), M::zero()),
                    _ => (M::one(), M::zero()),
                };
                seg.update(l..r, act);
                for x in &mut values[l..r] {
                    *x = act.0 * *x + act.1;
                }
                if n != 0 && step % 7 == 0 {
                    let i = rng.random(0..n);
                    values[i] = rng.random(..);
                    seg.set(i, RangePowerSumRangeLinear::single_agg(&values[i]));
                }
                let expected: [M; 5] =
                    std::array::from_fn(|k| values[l..r].iter().map(|&x| x.pow(k)).sum());
                assert_eq!(seg.fold(l..r), expected);
                assert_eq!(
                    seg.fold_all(),
                    std::array::from_fn(|k| values.iter().map(|&x| x.pow(k)).sum())
                );
                if n != 0 {
                    let i = rng.random(0..n);
                    assert_eq!(seg.get(i), std::array::from_fn(|k| values[i].pow(k)));
                }
            }
        }
    }

    #[test]
    fn test_extrema_under_clamps() {
        let mut rng = Xorshift::default();
        let mut inputs = Xorshift::default();
        for mut a in
            sequence_cases(&mut inputs, -100i64..=100, 0..=257).chain([vec![i64::MIN, 0, i64::MAX]])
        {
            let n = a.len();
            let mut min =
                LazySegmentTree::<FlattenLazy<MinOperation<_>, RangeChminChmaxAdd<i64>>>::from_keys(
                    a.iter().copied(),
                );
            let mut max =
                LazySegmentTree::<FlattenLazy<MaxOperation<_>, RangeChminChmaxAdd<i64>>>::from_keys(
                    a.iter().copied(),
                );
            let mut lower = LazySegmentTree::<
                FlattenLazy<MinOperation<_>, FlattenAct<MaxOperation<i64>>>,
            >::from_keys(a.iter().copied());
            let mut upper = LazySegmentTree::<
                FlattenLazy<MaxOperation<_>, FlattenAct<MinOperation<i64>>>,
            >::from_keys(a.iter().copied());
            let mut b = a.clone();
            let mut c = a.clone();
            for i in 0..=n {
                let (l, r) = if i < 2 {
                    (0, n)
                } else {
                    rng.random(WithEmptySegment(n))
                };
                let v = rng.random(-50..=50);
                lower.update(l..r, v);
                upper.update(l..r, v);
                for j in l..r {
                    b[j] = b[j].max(v);
                    c[j] = c[j].min(v);
                }
                let act = match i % 3 {
                    0 => RangeChminChmaxAdd::chmin(v),
                    1 => RangeChminChmaxAdd::chmax(v),
                    _ => RangeChminChmaxAdd::add(v),
                };
                min.update(l..r, act);
                max.update(l..r, act);
                for x in &mut a[l..r] {
                    *x = match i % 3 {
                        0 => v.min(*x),
                        1 => v.max(*x),
                        _ => *x + v,
                    };
                }
                let (l, r) = rng.random(WithEmptySegment(n));
                assert_eq!(
                    lower.fold(l..r),
                    b[l..r].iter().copied().min().unwrap_or(i64::MAX)
                );
                assert_eq!(
                    upper.fold(l..r),
                    c[l..r].iter().copied().max().unwrap_or(i64::MIN)
                );
                assert_eq!(
                    min.fold(l..r),
                    a[l..r].iter().copied().min().unwrap_or(i64::MAX)
                );
                assert_eq!(
                    max.fold(l..r),
                    a[l..r].iter().copied().max().unwrap_or(i64::MIN)
                );
            }
        }
    }

    #[test]
    fn test_range_add() {
        let mut rng = Xorshift::default();
        let mut inputs = Xorshift::default();
        for mut a in sequence_cases(&mut inputs, -4i64..=4, 0..=257).chain([vec![-100, 100, 0, 0]])
        {
            let n = a.len();
            let weights: Vec<_> = (0..n).map(|i| [-3, 3, 0, 1][i % 4]).collect();
            let mut weighted = a.clone();
            let mut tree = LazySegmentTree::<RangeSumRangeAdd<i64>>::from_vec(
                a.iter().copied().zip(weights.iter().copied()).collect(),
            );
            let mut add = LazySegmentTree::<
                RangeSumExtremumRangeAddUpdate<MinOperation<_>, AdditiveOperation<i64>>,
            >::from_keys(a.iter().copied());
            let indexed = a.iter().enumerate().map(|(i, &x)| (x, i));
            let mut min = LazySegmentTree::<RangeArgExtremumRangeAdd<MinOperation<_>>>::from_keys(
                indexed.clone(),
            );
            let mut max = LazySegmentTree::<RangeArgExtremumRangeAdd<MaxOperation<_>>>::from_keys(
                indexed.map(|(x, i)| (x, std::cmp::Reverse(i))),
            );
            let mut pair = LazySegmentTree::<RangeMinMaxRangeAdd<_>>::from_keys(a.iter().copied());
            for i in 0..=n {
                let (l, r) = if i == 0 {
                    (0, n)
                } else {
                    rng.random(WithEmptySegment(n))
                };
                let v = rng.random(-4..=4);
                min.update(l..r, v);
                max.update(l..r, v);
                pair.update(l..r, v);
                add.update(l..r, v);
                tree.update(l..r, v);
                for j in l..r {
                    a[j] += v;
                    weighted[j] += v * weights[j];
                }
                let (l, r) = rng.random(WithEmptySegment(n));
                let lo = (l..r)
                    .min_by_key(|&i| a[i])
                    .map_or((i64::MAX, usize::MAX), |i| (a[i], i));
                let hi = (l..r)
                    .min_by_key(|&i| std::cmp::Reverse(a[i]))
                    .map_or((i64::MIN, usize::MAX), |i| (a[i], i));
                assert_eq!(min.fold(l..r), lo);
                assert_eq!(max.fold(l..r), (hi.0, std::cmp::Reverse(hi.1)));
                assert_eq!(pair.fold(l..r), (lo.0, hi.0));
                assert_eq!(add.fold(l..r), (a[l..r].iter().sum(), lo.0, (r - l) as i64));
                assert_eq!(
                    tree.fold(l..r),
                    (weighted[l..r].iter().sum(), weights[l..r].iter().sum())
                );
                assert_eq!(
                    tree.fold_all(),
                    (weighted.iter().sum(), weights.iter().sum())
                );
            }
        }
    }

    #[test]
    fn test_sum_extrema_under_add_and_update() {
        let mut rng = Xorshift::default();
        let mut inputs = Xorshift::default();
        for mut a in sequence_cases(&mut inputs, -100i64..=100, 0..=257) {
            let n = a.len();
            let mut min =
                LazySegmentTree::<RangeSumExtremumRangeAddUpdate<MinOperation<_>>>::from_keys(
                    a.iter().copied(),
                );
            let mut max =
                LazySegmentTree::<RangeSumExtremumRangeAddUpdate<MaxOperation<_>>>::from_keys(
                    a.iter().copied(),
                );
            let mut assign = LazySegmentTree::<
                RangeSumExtremumRangeAddUpdate<MaxOperation<_>, LastOperation<i64>>,
            >::from_keys(a.iter().copied());
            let mut assigned = a.clone();
            for i in 0..=n {
                let (l, r) = if i < 3 {
                    (0, n)
                } else {
                    rng.random(WithEmptySegment(n))
                };
                let v = rng.random(-50..=50);
                assign.update(l..r, Some(v));
                assigned[l..r].fill(v);
                let act = if i % 2 == 0 {
                    a[l..r].fill(v);
                    RangeAddUpdate::Update(v)
                } else {
                    for x in &mut a[l..r] {
                        *x += v;
                    }
                    RangeAddUpdate::Add(v)
                };
                min.update(l..r, act);
                max.update(l..r, act);
                let (l, r) = rng.random(WithEmptySegment(n));
                let sum = a[l..r].iter().sum();
                let len = (r - l) as i64;
                assert_eq!(
                    assign.fold(l..r),
                    (
                        assigned[l..r].iter().sum(),
                        assigned[l..r].iter().copied().max().unwrap_or(i64::MIN),
                        len
                    )
                );
                assert_eq!(
                    min.fold(l..r),
                    (sum, a[l..r].iter().copied().min().unwrap_or(i64::MAX), len)
                );
                assert_eq!(
                    max.fold(l..r),
                    (sum, a[l..r].iter().copied().max().unwrap_or(i64::MIN), len)
                );
            }
        }
    }

    #[test]
    fn test_chmin_and_sum() {
        let mut inputs = Xorshift::default();
        let mut rng = Xorshift::default();
        for mut a in sequence_cases(&mut inputs, -100i64..=100, 0..=513).chain([
            vec![i64::MIN, i64::MAX],
            vec![i64::MIN + 1],
            vec![i64::MAX],
        ]) {
            let n = a.len();
            let mut tree = LazySegmentTree::<RangeSumRangeChmin<_>>::from_keys(a.iter().copied());
            assert_eq!(tree.fold_all().sum, a.iter().sum());
            if a.iter().any(|x| x.unsigned_abs() > 100) {
                if n == 1 {
                    tree.update(.., a[0] - 1);
                    assert_eq!(tree.get(0).sum, a[0] - 1);
                }
                continue;
            }
            for step in 0..=n {
                let (l, r) = if step % 11 == 0 {
                    (0, n)
                } else {
                    rng.random(WithEmptySegment(n))
                };
                let cap = rng.random(-100..=100);
                tree.update(l..r, cap);
                for x in &mut a[l..r] {
                    *x = cap.min(*x);
                }
                if n > 0 && step % 3 == 0 {
                    let k = rng.random(0..n);
                    a[k] = rng.random(-100..=100);
                    tree.set(k, RangeSumRangeChmin::single_agg(&a[k]));
                }
                let (l, r) = rng.random(WithEmptySegment(n));
                let result = tree.fold(l..r);
                assert_eq!(result.sum, a[l..r].iter().sum());
                assert_eq!(
                    result.max,
                    a[l..r].iter().copied().max().unwrap_or(i64::MIN)
                );
                assert_eq!(tree.fold_all().sum, a.iter().sum());
            }
        }
    }
}
