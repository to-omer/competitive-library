/// Returns each person's partner in a stable pairing, or `None` if none exists.
/// Each row lists all other people from most to least preferred.
pub fn stable_roommates(preferences: &[impl AsRef<[usize]>]) -> Option<Vec<usize>> {
    let n = preferences.len();
    let row = |i: usize| preferences[i].as_ref();
    let mut rank = vec![0u32; n * n];
    for i in 0..n {
        let inv = &mut rank[i * n..][..n];
        for (p, &j) in row(i).iter().enumerate() {
            inv[j] = p as u32;
        }
    }
    let rank = |i: usize, j: usize| rank[i * n + j] as usize;
    let mut first = vec![0; n];
    let mut last = vec![n; n];
    for start in 0..n {
        let mut i = start;
        loop {
            let j = *row(i).get(first[i])?;
            let p = rank(j, i);
            if p < last[j] {
                let old = std::mem::replace(&mut last[j], p);
                if old == n {
                    break;
                }
                i = row(j)[old];
            }
            first[i] += 1;
        }
    }

    // The first choice holds our proposal. The last is the proposal we hold.
    // Both endpoints move inward, so a rejected second choice stays rejected.
    let mut second: Vec<_> = first.iter().map(|&p| p + 1).collect();
    let mut path = Vec::new();
    let mut index = vec![usize::MAX; n];
    for start in 0..n {
        while !path.is_empty() || first[start] != last[start] {
            let mut i = path.pop().unwrap_or(start);
            index[i] = usize::MAX;
            if first[i] == last[i] {
                continue;
            }
            while index[i] == usize::MAX {
                index[i] = path.len();
                path.push(i);
                // Ends by last[i], who prefers i to the proposal they hold.
                loop {
                    let j = row(i)[second[i]];
                    if rank(j, i) < last[j] {
                        i = row(j)[last[j]];
                        break;
                    }
                    second[i] += 1;
                }
            }
            // Rotate the cycle of displaced proposers, retaining the path into it.
            for u in path.drain(index[i]..) {
                index[u] = usize::MAX;
                first[u] = second[u];
                second[u] += 1;
                let v = row(u)[first[u]];
                last[v] = rank(v, u);
                if first[u] > last[u] {
                    return None;
                }
            }
        }
    }
    Some((0..n).map(|i| row(i)[first[i]]).collect())
}

#[cfg(test)]
mod tests {
    use crate::{graph::stable_roommates, tools::Xorshift};

    fn stable(rows: &[Vec<usize>], mate: &[usize]) -> bool {
        for (i, row) in rows.iter().enumerate() {
            for &j in row {
                if mate[i] == j {
                    break;
                }
                if rows[j]
                    .iter()
                    .take_while(|&&k| k != mate[j])
                    .any(|&k| k == i)
                {
                    return false;
                }
            }
        }
        true
    }

    fn feasible(rows: &[Vec<usize>], mate: &mut [usize]) -> bool {
        let Some(i) = mate.iter().position(|&j| j == usize::MAX) else {
            return stable(rows, mate);
        };
        for j in i + 1..mate.len() {
            if mate[j] == usize::MAX {
                mate[i] = j;
                mate[j] = i;
                if feasible(rows, mate) {
                    return true;
                }
                mate[i] = usize::MAX;
                mate[j] = usize::MAX;
            }
        }
        false
    }

    #[test]
    fn pairing() {
        let mut rng = Xorshift::default();
        for n in (0..=8).chain([10]) {
            for k in 0..if n < 3 { 1 } else { 2048 } {
                let mut rows = Vec::new();
                for i in 0..n {
                    let mut row: Vec<_> = (0..n).filter(|&j| j != i).collect();
                    match k {
                        0 => {}
                        1 => row.sort_by_key(|&j| (j + n - i) % n),
                        2 if i < 3 => {
                            row[0] = (i + 1) % 3;
                            row[1] = (i + 2) % 3;
                        }
                        _ => rng.shuffle(&mut row),
                    }
                    rows.push(row);
                }
                let ans = stable_roommates(&rows);
                assert_eq!(
                    ans.is_some(),
                    feasible(&rows, &mut vec![usize::MAX; n]),
                    "{rows:?}"
                );
                if let Some(mate) = ans {
                    assert_eq!(mate.len(), n);
                    for i in 0..n {
                        assert_ne!(mate[i], i);
                        assert_eq!(mate[mate[i]], i);
                    }
                    assert!(stable(&rows, &mate), "{rows:?} {mate:?}");
                }
            }
        }
    }
}
