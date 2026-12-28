/// Returns the left-optimal stable matching as (left, right) pairs.
/// Each left vertex lists mutually acceptable partners in strict preference order.
/// Each item is (right, rank of this left vertex at right). Ranks at each right
/// vertex must be distinct, with smaller ranks preferred.
pub fn stable_matching<I, R>(
    right_size: usize,
    preferences: impl IntoIterator<Item = I>,
) -> Vec<(usize, usize)>
where
    I: IntoIterator<Item = (usize, R)>,
    R: Ord,
{
    let mut choices: Vec<_> = preferences
        .into_iter()
        .map(IntoIterator::into_iter)
        .collect();
    let mut held: Vec<Option<(u32, R)>> = (0..right_size).map(|_| None).collect();
    for mut left in 0..choices.len() as u32 {
        #[allow(clippy::while_let_on_iterator)] // A replacement changes which iterator to advance.
        while let Some((right, rank)) = choices[left as usize].next() {
            let partner = &mut held[right];
            if partner.as_ref().is_some_and(|(_, best)| *best < rank) {
                continue;
            }
            let Some((rejected, _)) = partner.replace((left, rank)) else {
                break;
            };
            left = rejected;
        }
    }
    held.into_iter()
        .enumerate()
        .filter_map(|(right, entry)| entry.map(|(left, _)| (left as usize, right)))
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::{algorithm::SliceCombinationsExt, graph::stable_matching, tools::Xorshift};

    #[test]
    fn left_optimal() {
        let mut rng = Xorshift::default();
        const N: usize = 6;
        for l in 0..=N {
            for r in 0..=N {
                let choices: Vec<_> = (0..=r).collect();
                for k in 0..80 {
                    let mut rank = vec![(0..l).collect::<Vec<_>>(); r];
                    for order in &mut rank {
                        if k == 0 {
                            order.reverse();
                        } else {
                            rng.shuffle(order);
                        }
                    }
                    let mut rows = vec![vec![]; l];
                    for (i, row) in rows.iter_mut().enumerate() {
                        row.extend((0..r).map(|j| (j, rank[j][i])));
                        if k != 0 {
                            rng.shuffle(row);
                        }
                        if k % 2 == 1 {
                            row.truncate(rng.rand(r as u64 + 1) as usize);
                        }
                    }
                    let mut pos = vec![vec![r + 1; r + 1]; l];
                    for (i, row) in rows.iter().enumerate() {
                        for (p, &(j, _)) in row.iter().enumerate() {
                            pos[i][j] = p;
                        }
                        pos[i][r] = r;
                    }
                    let mut best = vec![r + 1; l];
                    choices.for_each_product(l, |mate| {
                        let mut taken = [usize::MAX; N];
                        for (i, &j) in mate.iter().enumerate() {
                            if j != r {
                                if pos[i][j] > r || taken[j] != usize::MAX {
                                    return;
                                }
                                taken[j] = rank[j][i];
                            }
                        }
                        for (i, &j) in mate.iter().enumerate() {
                            if rows[i]
                                .iter()
                                .any(|&(v, p)| pos[i][v] < pos[i][j] && p < taken[v])
                            {
                                return;
                            }
                        }
                        for (i, &j) in mate.iter().enumerate() {
                            best[i] = best[i].min(pos[i][j]);
                        }
                    });
                    let mut got = vec![r; l];
                    for (i, j) in stable_matching(r, rows) {
                        assert_eq!(got[i], r);
                        assert!(pos[i][j] < r);
                        got[i] = pos[i][j];
                    }
                    assert_eq!(got, best);
                }
            }
        }
    }
}
