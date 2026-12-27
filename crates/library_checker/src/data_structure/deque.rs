use competitive::prelude::*;

#[verify::library_checker("deque", huge_pages)]
pub fn deque(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    let mut deque = std::collections::VecDeque::with_capacity(q);
    for _ in 0..q {
        sc!(t: BoundedInt<usize, 4>);
        match t {
            0 | 1 => {
                sc!(x: u32);
                if t == 0 {
                    deque.push_front(x);
                } else {
                    deque.push_back(x);
                }
            }
            2 => {
                deque.pop_front();
            }
            3 => {
                deque.pop_back();
            }
            _ => {
                sc!(i: BoundedInt<usize, 499_999>);
                pp!(deque[i]);
            }
        }
    }
}
