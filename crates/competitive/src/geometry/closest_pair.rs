use super::{Complex, TotalOrd};
use std::ops::{Add, Mul, Sub};

/// Returns distinct original indices minimizing squared distance.
pub fn closest_pair<T>(ps: &[Complex<T>]) -> Option<(usize, usize)>
where
    T: Copy + PartialOrd + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
{
    if ps.len() < 2 {
        return None;
    }
    let mut a: Vec<_> = ps.iter().copied().enumerate().collect();
    a.sort_unstable_by_key(|&(_, p)| TotalOrd(p.re));
    let mut buf = vec![a[0]; a.len()];
    let dx = abs_diff(ps[0].re, ps[1].re);
    let dy = abs_diff(ps[0].im, ps[1].im);
    let mut best = (dx * dx + dy * dy, 0, 1);
    divide_and_conquer(&mut a, &mut buf, &mut best);
    Some((best.1, best.2))
}

fn abs_diff<T>(a: T, b: T) -> T
where
    T: PartialOrd + Sub<Output = T>,
{
    if a < b { b - a } else { a - b }
}

fn divide_and_conquer<T>(
    a: &mut [(usize, Complex<T>)],
    buf: &mut [(usize, Complex<T>)],
    best: &mut (T, usize, usize),
) where
    T: Copy + PartialOrd + Sub<Output = T> + Add<Output = T> + Mul<Output = T>,
{
    let n = a.len();
    if n <= 1 {
        return;
    }
    let mid = n / 2;
    let x = a[mid].1.re;
    let (l, r) = a.split_at_mut(mid);
    divide_and_conquer(l, &mut buf[..mid], best);
    divide_and_conquer(r, &mut buf[mid..], best);
    let (mut i, mut j) = (0, 0);
    for slot in buf.iter_mut() {
        if j == r.len() || i < l.len() && l[i].1.im <= r[j].1.im {
            *slot = l[i];
            i += 1;
        } else {
            *slot = r[j];
            j += 1;
        }
    }
    a.copy_from_slice(buf);
    let mut k = 0;
    for &(i, p) in a.iter() {
        let dx = abs_diff(p.re, x);
        if dx * dx >= best.0 {
            continue;
        }
        for &(j, q) in buf[..k].iter().rev() {
            let dy = p.im - q.im;
            if dy * dy >= best.0 {
                break;
            }
            let dx = abs_diff(p.re, q.re);
            let dist = dx * dx + dy * dy;
            if dist < best.0 {
                *best = (dist, i, j);
            }
        }
        buf[k] = (i, p);
        k += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geometry::closest_pair_integer, tools::Xorshift};

    #[test]
    fn test_closest_pair() {
        let mut rng = Xorshift::default();
        let strips = crate::tools::testutil::integer_cases(2..=1000u64).map(|y| {
            vec![
                Complex::new(10, 0),
                Complex::new(0, y),
                Complex::new(11, y / 2),
                Complex::new(1, y + 1),
            ]
        });
        for ps in strips.chain((0..=160).map(|n| {
            (0..n)
                .map(|_| Complex::new(rng.rand(1001), rng.rand(1001)))
                .collect()
        })) {
            let distance = |i: usize, j: usize| {
                ps[i].re.abs_diff(ps[j].re).pow(2) + ps[i].im.abs_diff(ps[j].im).pow(2)
            };
            let expected = (0..ps.len())
                .flat_map(|i| (0..i).map(move |j| distance(i, j)))
                .min();
            assert_eq!(
                closest_pair(&ps).map(|(i, j)| {
                    assert_ne!(i, j);
                    distance(i, j)
                }),
                expected
            );
            let wide: Vec<_> = ps
                .iter()
                .map(|p| p.map(|x| (i128::from(x) << 52) + (1i128 << 90)))
                .collect();
            assert_eq!(
                closest_pair_integer(&wide).map(|(i, j)| {
                    assert_ne!(i, j);
                    distance(i, j)
                }),
                expected
            );
        }
    }

    #[test]
    fn decimal_distances() {
        use crate::tools::testutil::{for_float, point_sets};
        for ps in point_sets() {
            let distance =
                |i: usize, j: usize| (ps[i].map(i128::from) - ps[j].map(i128::from)).norm();
            let best = (0..ps.len())
                .flat_map(|i| (0..i).map(move |j| distance(i, j)))
                .min();
            for_float!(|f, _value, _tol| {
                let points: Vec<_> = ps
                    .iter()
                    .map(|p| p.map(|x| f(f64::from(x) / 10.)))
                    .collect();
                assert_eq!(
                    closest_pair(&points).map(|(i, j)| {
                        assert_ne!(i, j);
                        distance(i, j)
                    }),
                    best
                );
            });
        }
    }
}
