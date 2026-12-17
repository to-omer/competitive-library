/// Rightmost row minima of a totally monotone matrix with at least one column.
pub fn smawk<T, F>(rows: usize, cols: usize, cost: &F) -> Vec<usize>
where
    T: Ord,
    F: Fn(usize, usize) -> T,
{
    fn solve<T, F>(rows: &[usize], cols: &[usize], cost: &F, argmins: &mut [usize])
    where
        T: Ord,
        F: Fn(usize, usize) -> T,
    {
        if rows.is_empty() {
            return;
        }
        let mut reduced = Vec::with_capacity(rows.len().min(cols.len()));
        for &col in cols {
            while let Some(&previous) = reduced.last() {
                let row = rows[reduced.len() - 1];
                if cost(row, col) <= cost(row, previous) {
                    reduced.pop();
                } else {
                    break;
                }
            }
            if reduced.len() < rows.len() {
                reduced.push(col);
            }
        }
        let odd_rows: Vec<_> = rows.iter().copied().skip(1).step_by(2).collect();
        solve(&odd_rows, &reduced, cost, argmins);
        let mut lower = 0;
        for row_position in (0..rows.len()).step_by(2) {
            let upper = if row_position + 1 < rows.len() {
                let target = argmins[rows[row_position + 1]];
                lower
                    + reduced[lower..]
                        .iter()
                        .position(|&col| col == target)
                        .expect("SMAWK odd-row minimum must remain in the reduced columns")
            } else {
                reduced.len() - 1
            };
            let row = rows[row_position];
            let mut best = lower;
            for position in lower + 1..=upper {
                if cost(row, reduced[position]) <= cost(row, reduced[best]) {
                    best = position;
                }
            }
            argmins[row] = reduced[best];
            lower = upper;
        }
    }

    let row_indices: Vec<_> = (0..rows).collect();
    let col_indices: Vec<_> = (0..cols).collect();
    let mut argmins = vec![0; rows];
    solve(&row_indices, &col_indices, cost, &mut argmins);
    argmins
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::{exhaustive_sequences, integer_cases};

    #[test]
    fn rightmost_minimum() {
        for steps in exhaustive_sequences(0..=3, 0..=6) {
            let mut x = 0i32;
            let rows: Vec<_> = steps
                .into_iter()
                .map(|step| {
                    x += step;
                    x
                })
                .collect();
            for cols in 1..=10 {
                let cost = |i: usize, j: usize| (rows[i] - 2 * j as i32).abs();
                let expected: Vec<_> = (0..rows.len())
                    .map(|i| (0..cols).rev().min_by_key(|&j| cost(i, j)).unwrap())
                    .collect();
                assert_eq!(smawk(rows.len(), cols, &cost), expected);
            }
        }
        for n in integer_cases(1..=1024usize) {
            assert_eq!(smawk(n, n, &|_, _| 0), vec![n - 1; n]);
        }
    }
}
