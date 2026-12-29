use super::{DualSegmentTree, HeavyLightPathUpdateBackend, MonoidAct};
use std::ops::Range;

impl<M> HeavyLightPathUpdateBackend for DualSegmentTree<M>
where
    M: MonoidAct<Key: Clone, Act: PartialEq>,
{
    type Key = M::Key;
    type Value = M::Key;
    type Action = M::Act;

    fn encode(key: Self::Key) -> Self::Value {
        key
    }
    fn decode(value: &Self::Value) -> Self::Key {
        value.clone()
    }

    fn from_keys(keys: impl ExactSizeIterator<Item = Self::Key>) -> Self {
        Self::from_keys(keys)
    }

    fn get(&self, index: usize) -> Self::Key {
        self.get(index)
    }

    fn update(&mut self, range: Range<usize>, action: Self::Action) {
        self.update(range, action);
    }

    fn apply_slice(values: &mut [Self::Value], action: &Self::Action) {
        for value in values {
            M::act_assign(value, action);
        }
    }
}
