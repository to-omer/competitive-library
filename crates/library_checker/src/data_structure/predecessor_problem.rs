use competitive::data_structure::{BitSearch, BitSet, DaryBitSet};
use competitive::prelude::*;

#[verify::library_checker("predecessor_problem", include("DaryBitSet"), huge_pages)]
pub fn predecessor_problem(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(_n, q, bits: @BitSet::from_binary);
    let mut set = DaryBitSet::from(bits);
    sc!(queries: [(BoundedInt<u32, 4>, BoundedInt<u32, 9_999_999>); iter q]);
    let answers = queries.filter_map(|(t, k)| {
        let k = k as usize;
        match t {
            0 | 1 => {
                set.set(k, t == 0);
                None
            }
            2 => Some(i32::from(set.get(k))),
            _ => {
                let search = if t == 4 {
                    BitSearch::Before
                } else {
                    BitSearch::AtOrAfter
                };
                let bound = k + usize::from(t == 4);
                Some(set.find_one(bound, search).map_or(-1, |i| i as i32))
            }
        }
    });
    pp!(@lf @it answers);
}
