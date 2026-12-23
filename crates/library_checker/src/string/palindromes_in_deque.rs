use competitive::prelude::*;
use competitive::string::PalindromeDeque;
use competitive::tools::Byte1;

#[verify::library_checker("palindromes_in_deque", include("Eertree"), huge_pages)]
pub fn palindromes_in_deque(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q: usize);
    let mut deque = PalindromeDeque::with_capacity(q);
    for _ in 0..q {
        sc!(op: BoundedInt<usize, 3>);
        match op {
            0 | 1 => {
                sc!(c: Byte1);
                if op == 0 {
                    deque.push_front(c);
                } else {
                    deque.push_back(c);
                }
            }
            2 => {
                deque.pop_front();
            }
            _ => {
                deque.pop_back();
            }
        }
        pp!(
            deque.distinct_count(),
            deque.longest_prefix(),
            deque.longest_suffix()
        );
    }
}
