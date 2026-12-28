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

impl<V> DijkstraQueue<i64, V> for RadixHeapU64<V> {
    #[inline]
    fn push(&mut self, distance: i64, vertex: V) {
        self.push((distance ^ i64::MIN) as u64, vertex);
    }

    #[inline]
    fn pop(&mut self) -> Option<(i64, V)> {
        self.pop().map(|(d, v)| ((d as i64) ^ i64::MIN, v))
    }
}
