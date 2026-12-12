use super::{
    BstDataMutRef, BstImmutRef, BstSpec, LazyMapAct, LazyMapMonoid, LazyMapMonoidWithKeyAct,
    MapAgg, Monoid, MonoidAct,
};
use std::{fmt, fmt::Debug, mem::replace};

pub trait BstDataAccess<Tag> {
    type Value: ?Sized;

    fn bst_data(&self) -> &Self::Value;

    fn bst_data_mut(&mut self) -> &mut Self::Value;
}

pub struct MonoidAggElement<M>
where
    M: Monoid,
{
    pub agg: M::T,
}

impl<M> Debug for MonoidAggElement<M>
where
    M: Monoid<T: Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MonoidAggElement")
            .field("agg", &self.agg)
            .finish()
    }
}

impl<M> MonoidAggElement<M>
where
    M: Monoid,
{
    pub fn top_down<Spec>(_node: BstDataMutRef<'_, Spec>)
    where
        Spec: BstSpec<Data: BstDataAccess<marker::MonoidAgg, Value = Self>>,
    {
    }

    pub fn bottom_up<Spec>(mut node: BstDataMutRef<'_, Spec>)
    where
        Spec: BstSpec<Data: BstDataAccess<marker::MonoidAgg, Value = Self>>,
    {
        let mut agg = node.reborrow().into_data().bst_data().agg.clone();
        if let Ok(left) = node.reborrow().left().descend() {
            agg = M::operate(&left.into_data().bst_data().agg, &agg);
        }
        if let Ok(right) = node.reborrow().right().descend() {
            agg = M::operate(&agg, &right.into_data().bst_data().agg);
        }
        node.data_mut().bst_data_mut().agg = agg;
    }
}

pub struct MonoidActElement<M>
where
    M: MonoidAct,
{
    pub key: M::Key,
    pub act: M::Act,
}

impl<M> Debug for MonoidActElement<M>
where
    M: MonoidAct<Key: Debug, Act: Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MonoidActElement")
            .field("key", &self.key)
            .field("act", &self.act)
            .finish()
    }
}

impl<M> MonoidActElement<M>
where
    M: MonoidAct,
{
    pub fn from_key(key: M::Key) -> Self {
        Self {
            key,
            act: M::unit(),
        }
    }

    pub fn update_act<Spec>(mut node: BstDataMutRef<'_, Spec>, act: &M::Act)
    where
        Spec: BstSpec<Data: BstDataAccess<marker::MonoidAct, Value = Self>>,
    {
        M::operate_assign(&mut node.data_mut().bst_data_mut().act, act);
        M::act_assign(&mut node.data_mut().bst_data_mut().key, act);
    }

    pub fn top_down<Spec>(mut node: BstDataMutRef<'_, Spec>)
    where
        Spec: BstSpec<Data: BstDataAccess<marker::MonoidAct, Value = Self>>,
    {
        let act = replace(&mut node.data_mut().bst_data_mut().act, M::unit());
        if let Ok(left) = node.reborrow_datamut().left().descend() {
            Self::update_act(left, &act);
        }
        if let Ok(right) = node.reborrow_datamut().right().descend() {
            Self::update_act(right, &act);
        }
    }
}

pub struct LazyMapElement<L>
where
    L: LazyMapMonoid,
{
    pub key: L::Key,
    pub agg: MapAgg<L>,
    pub act: LazyMapAct<L>,
}

impl<L> Debug for LazyMapElement<L>
where
    L: LazyMapMonoid<Key: Debug>,
    MapAgg<L>: Debug,
    LazyMapAct<L>: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LazyMapElement")
            .field("key", &self.key)
            .field("agg", &self.agg)
            .field("act", &self.act)
            .finish()
    }
}

impl<L> LazyMapElement<L>
where
    L: LazyMapMonoid,
{
    pub fn from_key(key: L::Key) -> Self {
        let agg = L::single_agg(&key);
        Self {
            key,
            agg,
            act: L::act_unit(),
        }
    }

    pub fn update_act<Spec>(node: BstDataMutRef<'_, Spec>, act: &LazyMapAct<L>)
    where
        L: LazyMapMonoidWithKeyAct,
        Spec: BstSpec<Data: BstDataAccess<marker::LazyMap, Value = Self>>,
    {
        if !L::is_act_unit(act) {
            Self::apply_non_unit(node, act);
        }
    }

    pub fn top_down<Spec>(mut node: BstDataMutRef<'_, Spec>)
    where
        L: LazyMapMonoidWithKeyAct,
        Spec: BstSpec<Data: BstDataAccess<marker::LazyMap, Value = Self>>,
    {
        if L::is_act_unit(&node.reborrow().into_data().bst_data().act) {
            return;
        }
        let act = replace(&mut node.data_mut().bst_data_mut().act, L::act_unit());
        if let Ok(left) = node.reborrow_datamut().left().descend() {
            Self::apply_non_unit(left, &act);
        }
        if let Ok(right) = node.reborrow_datamut().right().descend() {
            Self::apply_non_unit(right, &act);
        }
    }

    pub fn bottom_up<Spec>(mut node: BstDataMutRef<'_, Spec>)
    where
        Spec: BstSpec<Data: BstDataAccess<marker::LazyMap, Value = Self>>,
    {
        let mut agg = L::single_agg(&node.reborrow().into_data().bst_data().key);
        if let Ok(left) = node.reborrow().left().descend() {
            agg = L::agg_operate(&left.into_data().bst_data().agg, &agg);
        }
        if let Ok(right) = node.reborrow().right().descend() {
            agg = L::agg_operate(&agg, &right.into_data().bst_data().agg);
        }
        node.data_mut().bst_data_mut().agg = agg;
    }

    fn apply_non_unit<Spec>(mut node: BstDataMutRef<'_, Spec>, act: &LazyMapAct<L>)
    where
        L: LazyMapMonoidWithKeyAct,
        Spec: BstSpec<Data: BstDataAccess<marker::LazyMap, Value = Self>>,
    {
        L::act_operate_assign(&mut node.data_mut().bst_data_mut().act, act);
        node.data_mut().bst_data_mut().key =
            L::act_key(&node.reborrow().into_data().bst_data().key, act);
        if let Some(nxlazy) = L::act_agg(&node.reborrow().into_data().bst_data().agg, act) {
            node.data_mut().bst_data_mut().agg = nxlazy;
        } else {
            // Descent must also propagate any pending reversal before rebuilding.
            Spec::top_down(node.reborrow_datamut());
            Spec::bottom_up(node);
        }
    }
}

pub trait BstSize {
    fn bst_size(&self) -> usize;
}

impl<T> BstSize for T
where
    T: BstDataAccess<marker::Size, Value = usize>,
{
    fn bst_size(&self) -> usize {
        *self.bst_data()
    }
}

/// Subtree sizes for nonempty trees with at most `usize::MAX / 2` nodes.
pub struct ReversibleSize {
    total: usize,
    left_and_reverse: usize,
}

impl ReversibleSize {
    pub fn new(left: usize, right: usize) -> Self {
        Self {
            total: left + 1 + right,
            left_and_reverse: left << 1,
        }
    }

    pub fn from_children<Spec>(node: BstImmutRef<'_, Spec>) -> Self
    where
        Spec: BstSpec<Data: BstSize>,
    {
        let left = node
            .reborrow()
            .left()
            .descend()
            .map_or(0, |left| left.into_data().bst_size());
        let right = node
            .reborrow()
            .right()
            .descend()
            .map_or(0, |right| right.into_data().bst_size());
        Self::new(left, right)
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn left_size(&self) -> usize {
        self.left_and_reverse >> 1
    }

    pub fn is_reversed(&self) -> bool {
        self.left_and_reverse & 1 != 0
    }

    pub fn reverse(&mut self) {
        // 2 * left + bit becomes 2 * right + (1 - bit).
        self.left_and_reverse = (self.total << 1) - 1 - self.left_and_reverse;
    }

    pub fn clear_reverse(&mut self) {
        self.left_and_reverse &= !1;
    }
}

pub mod marker {
    pub enum Key {}
    pub enum Size {}
    pub enum MonoidAgg {}
    pub enum MonoidAct {}
    pub enum LazyMap {}
}

#[cfg(kani)]
mod verification {
    use super::ReversibleSize;

    #[kani::proof]
    fn proof_reversible_size() {
        let left: usize = kani::any();
        let right: usize = kani::any();
        kani::assume(left < usize::MAX / 2);
        kani::assume(right < usize::MAX / 2 - left);
        let mut size = ReversibleSize::new(left, right);
        size.reverse();
        kani::assert(
            size.left_size() == right && size.is_reversed(),
            "For any subtree with at most usize::MAX / 2 nodes, reversal exchanges the child sizes and sets the pending flag",
        );
        size.reverse();
        kani::assert(
            size.left_size() == left && !size.is_reversed() && size.total() == left + right + 1,
            "Two reversals restore the original sizes and clear the pending flag",
        );
        kani::cover!(size.total() == usize::MAX / 2 && right == 0);
    }
}
