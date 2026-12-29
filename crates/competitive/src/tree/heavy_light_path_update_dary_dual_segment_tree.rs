use super::{DaryDualKernel, DaryDualSegmentTree, HeavyLightPathUpdateBackend};
use std::ops::Range;

impl<K, T> HeavyLightPathUpdateBackend for DaryDualSegmentTree<K>
where
    K: DaryDualKernel<Key = T, Output = T, Action: Clone>,
{
    type Key = K::Key;
    type Value = K::Value;
    type Action = K::Action;

    fn encode(key: Self::Key) -> Self::Value {
        K::encode(key)
    }
    fn decode(value: &Self::Value) -> Self::Key {
        K::decode(*value)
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
        let tag = K::prepare(action.clone());
        for value in values {
            *value = K::apply(*value, tag);
        }
    }
}
