use super::{Point3D, Signed, Xorshift};
use std::collections::HashMap;

/// Distinct original indices minimizing squared distance in expected linear time.
pub fn closest_pair_3d<T>(ps: &[Point3D<T>]) -> Option<(usize, usize)>
where
    T: Signed + std::hash::Hash,
{
    if ps.len() < 2 {
        return None;
    }
    let origin = ps[0];
    let point = |i: usize| ps[i] - origin;
    let mut ids: Vec<_> = (0..ps.len()).collect();
    Xorshift::new().shuffle(&mut ids);
    let mut pair = (ids[0], ids[1]);
    let mut best = (point(pair.0) - point(pair.1)).norm();
    let mut cells: HashMap<_, Vec<usize>> = HashMap::new();
    let mut width = T::zero();
    let offsets = [-T::one(), T::zero(), T::one()];
    for (k, &i) in ids.iter().enumerate() {
        if best == T::zero() {
            break;
        }
        let w = best.isqrt();
        let cell = |i| point(i).map(|x| x.div_euclid(w));
        if width != w {
            width = w;
            cells.clear();
            for &j in &ids[..k] {
                cells.entry(cell(j)).or_default().push(j);
            }
        }
        let c = cell(i);
        let p = point(i);
        for x in offsets {
            for y in offsets {
                for z in offsets {
                    if let Some(bucket) = cells.get(&(c + Point3D::new(x, y, z))) {
                        for &j in bucket {
                            let d = (p - point(j)).norm();
                            if d < best {
                                best = d;
                                pair = (i, j);
                            }
                        }
                    }
                }
            }
        }
        cells.entry(c).or_default().push(i);
    }
    Some(pair)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::exhaustive_sequences;

    #[test]
    fn test_closest() {
        let ps = [-1_000_000_000i128, 1_000_000_000, 0, 1].map(|x| Point3D::new(x, x, x));
        assert!(matches!(closest_pair_3d(&ps), Some((2, 3) | (3, 2))));
        for x in crate::tools::testutil::integer_cases(i128::MIN + 1..=i128::MAX) {
            let edge = [x, x - 1].map(|x| Point3D::new(x, x, x));
            assert!(matches!(closest_pair_3d(&edge), Some((0, 1) | (1, 0))));
        }
        let far = &ps[..2];
        assert!(matches!(closest_pair_3d(far), Some((0, 1) | (1, 0))));
        let grid: Vec<_> = (0..8)
            .map(|i| Point3D::new(i % 2 - 1, (i / 2) % 2, i / 4))
            .collect();
        for ps in exhaustive_sequences(grid, 0..=4) {
            let expected = ps
                .iter()
                .enumerate()
                .flat_map(|(i, &p)| ps[..i].iter().map(move |&q| (p - q).norm()))
                .min();
            assert_eq!(
                closest_pair_3d(&ps).map(|(i, j)| {
                    assert_ne!(i, j);
                    (ps[i] - ps[j]).norm()
                }),
                expected
            );
        }
        let mut rng = Xorshift::default();
        for n in 2..=100 {
            let ps: Vec<_> = (0..n)
                .map(|_| Point3D::new(0, 0, 0).map(|_| rng.rand(20001) as i64 - 10000))
                .collect();
            let expected = ps
                .iter()
                .enumerate()
                .flat_map(|(i, &p)| ps[..i].iter().map(move |&q| (p - q).norm()))
                .min();
            assert_eq!(
                closest_pair_3d(&ps).map(|(i, j)| {
                    assert_ne!(i, j);
                    (ps[i] - ps[j]).norm()
                }),
                expected
            );
        }
    }

    #[test]
    fn near_type_limits() {
        use crate::tools::testutil::point_sets;
        for ps in point_sets() {
            let ps: Vec<_> = ps
                .into_iter()
                .enumerate()
                .map(|(i, p)| Point3D::new(p.re, p.im, (i % 7) as i16))
                .collect();
            let distance =
                |i: usize, j: usize| (ps[i].map(i128::from) - ps[j].map(i128::from)).norm();
            let expected = (0..ps.len())
                .flat_map(|i| (0..i).map(move |j| distance(i, j)))
                .min();
            assert_eq!(
                closest_pair_3d(&ps).map(|(i, j)| {
                    assert_ne!(i, j);
                    distance(i, j)
                }),
                expected
            );
        }
    }
}
