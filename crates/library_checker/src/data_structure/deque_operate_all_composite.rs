use competitive::prelude::*;
use competitive::{
    algebra::LinearOperation, data_structure::DequeAggregation, num::mint_basic::MInt998244353 as M,
};

#[verify::library_checker(
    "deque_operate_all_composite",
    include("LinearOperation", "MInt", "sliding_window_aggregation"),
    huge_pages
)]
pub fn deque_operate_all_composite(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    let mut deq = DequeAggregation::<LinearOperation<_>>::with_capacity(q);
    for _ in 0..q {
        sc!(t: BoundedInt<usize, 4>);
        match t {
            0 | 1 => {
                sc!(a: M, b: M);
                if t == 0 {
                    deq.push_front((a, b));
                } else {
                    deq.push_back((a, b));
                }
            }
            2 => {
                deq.pop_front();
            }
            3 => {
                deq.pop_back();
            }
            _ => {
                sc!(x: M);
                let (a, b) = deq.fold_all();
                pp!(a * x + b);
            }
        }
    }
}
