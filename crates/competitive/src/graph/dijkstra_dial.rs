use super::{DialQueue, shortest_path::DijkstraQueue};

impl<K, V, const MAX_WEIGHT: usize> DijkstraQueue<K, V> for DialQueue<MAX_WEIGHT, V>
where
    K: TryInto<usize> + TryFrom<usize>,
{
    #[inline]
    fn push(&mut self, distance: K, vertex: V) {
        self.push(distance.try_into().ok().unwrap(), vertex);
    }

    #[inline]
    fn pop(&mut self) -> Option<(K, V)> {
        self.pop()
            .map(|(distance, vertex)| (K::try_from(distance).ok().unwrap(), vertex))
    }
}
