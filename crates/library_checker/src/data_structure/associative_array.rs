use competitive::data_structure::HashMapU64;
use competitive::prelude::*;

#[verify::library_checker("associative_array", include("HashMapU64"), huge_pages)]
pub fn associative_array(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    let mut map = HashMapU64::with_capacity(q);
    for _ in 0..q {
        sc!(t: BoundedInt<usize, 1>, k: BoundedInt<u64, 1_000_000_000_000_000_000>);
        if t == 0 {
            sc!(v: BoundedInt<u64, 1_000_000_000_000_000_000>);
            map.insert(k, v);
        } else {
            pp!(map.get(&k).copied().unwrap_or(0));
        }
    }
}
