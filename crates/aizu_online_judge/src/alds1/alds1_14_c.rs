use competitive::prelude::*;
use competitive::string::{Mersenne61x1, RollingHasher};

#[verify::aizu_online_judge("ALDS1_14_C", include("RollingHash"))]
pub fn alds1_14_c(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(h, w, rows: [Bytes; iter h]);
    let grid = Mersenne61x1::hash_grid(rows.map(|s| s.into_iter().map(u64::from)));
    sc!(r, c, rows: [Bytes; iter r]);
    let pattern =
        Mersenne61x1::hash_grid(rows.map(|s| s.into_iter().map(u64::from))).hash_range(.., ..);
    for i in r..=h {
        for j in c..=w {
            if grid.hash_range(i - r..i, j - c..j) == pattern {
                pp!(i - r, j - c);
            }
        }
    }
}
