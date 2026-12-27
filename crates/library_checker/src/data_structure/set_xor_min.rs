use competitive::data_structure::BinaryTrie;
use competitive::prelude::*;

#[verify::library_checker("set_xor_min", include("BinaryTrie"), huge_pages)]
pub fn set_xor_min(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    let mut set = BinaryTrie::with_capacity(30, q);
    for _ in 0..q {
        sc!(t: BoundedInt<usize, 2>, x: BoundedInt<u64, 1_073_741_823>);
        match t {
            0 => {
                set.insert_unique(x);
            }
            1 => {
                set.remove(x);
            }
            _ => pp!(set.min_xor(x).unwrap()),
        }
    }
}
