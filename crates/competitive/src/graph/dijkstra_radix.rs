use super::{RadixHeapU64, shortest_path::DijkstraQueue};

impl<V> DijkstraQueue<u64, V> for RadixHeapU64<V> {
    #[inline]
    fn push(&mut self, distance: u64, vertex: V) {
        self.push(distance, vertex);
    }

    #[inline]
    fn pop(&mut self) -> Option<(u64, V)> {
        self.pop()
    }
}
