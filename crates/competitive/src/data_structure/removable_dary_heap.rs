use super::{
    DaryHeapI32, DaryHeapI64, DaryHeapI128, DaryHeapU32, DaryHeapU64, DaryHeapU128,
    RemovableHeapBackend,
};

macro_rules! impl_removable_dary_heap {
    ($heap:ty, $item:ty) => {
        impl RemovableHeapBackend for $heap {
            type Item = $item;
            type Peek<'a> = $item;

            fn with_capacity(capacity: usize) -> Self {
                Self::with_capacity(capacity)
            }

            fn len(&self) -> usize {
                self.len()
            }

            fn clear(&mut self) {
                self.clear();
            }

            fn push(&mut self, value: Self::Item) {
                self.push(value);
            }

            fn peek(&self) -> Option<Self::Peek<'_>> {
                self.peek()
            }

            fn pop(&mut self) -> Option<Self::Item> {
                self.pop()
            }
        }
    };
}

impl_removable_dary_heap!(DaryHeapI32, i32);
impl_removable_dary_heap!(DaryHeapI64, i64);
impl_removable_dary_heap!(DaryHeapI128, i128);
impl_removable_dary_heap!(DaryHeapU32, u32);
impl_removable_dary_heap!(DaryHeapU64, u64);
impl_removable_dary_heap!(DaryHeapU128, u128);
