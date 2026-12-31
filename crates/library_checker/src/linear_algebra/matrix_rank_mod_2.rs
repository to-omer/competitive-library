use competitive::prelude::*;
use competitive::{data_structure::BitSet, math::BitMatrix};

#[verify::library_checker("matrix_rank_mod_2", include("BitMatrix"), huge_pages)]
pub fn matrix_rank_mod_2(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, m);
    if m == 0 {
        pp!(0);
        return;
    }
    // Transpose very tall matrices to avoid allocating millions of short rows.
    let transpose = n / 2 > m;
    let mut a = BitMatrix::zeros(if transpose { (m, n) } else { (n, m) });
    if transpose {
        let mut words = vec![0u64; m];
        for first in (0..n).step_by(64) {
            words.fill(0);
            for i in 0..64.min(n - first) {
                sc!(row: &str);
                for (word, b) in words.iter_mut().zip(row.bytes()) {
                    *word |= u64::from(b == b'1') << i;
                }
            }
            for (row, &word) in a.data.iter_mut().zip(&words) {
                row.words_mut()[first / 64] = word;
            }
            if m < 64
                && first == 0
                && n >= 64
                && BitMatrix::new_with((m, 64), |row, col| a[row].get(col)).rank() == m
            {
                pp!(m);
                return;
            }
        }
    } else {
        for row in &mut a.data {
            sc!(s: &str);
            *row = BitSet::from_binary(s).unwrap();
        }
    }
    pp!(a.rank());
}
