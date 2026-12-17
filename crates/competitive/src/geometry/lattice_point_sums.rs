use super::{Associative, ExpBits, Magma, Monoid, One, Signed, Unital, Zero, floor_monoid_product};
use std::ops::{Add, Div, Mul, Neg};

/// Sums p^x q^y x^i y^j for i<X, j<Y over ax+by<=c. With p=q=1,
/// entry [0][0] counts lattice points. None indicates an unbounded strip.
/// Weights must be invertible. Coefficient products, determinants, c-ax and quotients must fit in I.
/// Each piece's width w and |a|w + (|b|-1) must fit in I::Unsigned.
pub fn lattice_point_sums<I, T, const X: usize, const Y: usize>(
    lines: &[(I, I, I)],
    p: T,
    q: T,
) -> Option<[[T; Y]; X]>
where
    I: Signed,
    I::Unsigned: ExpBits,
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T> + Neg<Output = T> + Div<Output = T>,
{
    let mut ans = [[T::zero(); Y]; X];
    let (mut left, mut right) = (None, None);
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    for &(a, b, c) in lines {
        if b != I::zero() {
            if b > I::zero() {
                upper.push((a, c, b));
            } else {
                lower.push((a, c, b));
            }
        } else if a > I::zero() {
            let x = c.div_euclid(a);
            right = Some(right.map_or(x, |r: I| r.min(x)));
        } else if a < I::zero() {
            left = left.max(Some(c.div_euclid(a)));
        } else if c < I::zero() {
            return Some(ans);
        }
    }
    if left.zip(right).is_some_and(|(l, r)| l > r) {
        return Some(ans);
    }
    if lower.is_empty() || upper.is_empty() {
        return None;
    }
    let lo = envelope(lower);
    let hi = envelope(upper);
    let (mut i, mut j) = (0, 0);
    while i < lo.len() && j < hi.len() {
        let (x, (a, b, m)) = lo[i];
        let (y, (c, d, n)) = hi[j];
        let u = lo.get(i + 1).and_then(|e| e.0);
        let v = hi.get(j + 1).and_then(|e| e.0);
        let end = u.into_iter().chain(v).min();
        i += usize::from(u == end);
        j += usize::from(v == end);
        let mut l = left.max(x).max(y);
        let mut r = right;
        // m < 0 < n, so feasibility is (an-cm)x <= bn-dm.
        let s = a * n - c * m;
        if s != I::zero() {
            let bound = (b * n - d * m).div_euclid(s);
            if s > I::zero() {
                r = Some(r.map_or(bound, |x| x.min(bound)));
            } else {
                l = l.max(Some(bound));
            }
        } else if b * n < d * m {
            continue;
        }
        if l.zip(end).is_some_and(|(l, end)| l >= end) || l.zip(r).is_some_and(|(l, r)| l > r) {
            continue;
        }
        let l = l?;
        let r = r.into_iter().chain(end.map(|x| x - I::one())).min()?;
        for (a, b, m, sign) in [(c, d, n, T::one()), (a, b, m, -T::one())] {
            let upper = m > I::zero();
            let backward = if upper { a > I::zero() } else { a < I::zero() };
            let start = if backward { r } else { l };
            let y = b - a * start;
            let height = y.div_euclid(m);
            let rem = y.rem_euclid(m);
            // The upper staircase starts one step above floor(y/m), the lower at ceil(y/m).
            let base = if upper { -I::one() } else { I::zero() };
            let mut offset = LatticePath::<T, X, Y>::unit();
            offset.x = AxisTranslation::pow(
                AxisTranslation::step(p, start < I::zero()),
                start.abs_diff(I::zero()),
            );
            offset.y = AxisTranslation::pow(
                AxisTranslation::step(q, height < base),
                height.abs_diff(base),
            );
            let mut horizontal = LatticePath {
                x: AxisTranslation::step(p, backward),
                ..LatticePath::unit()
            };
            horizontal.x.sum = AxisTranslation::step(p, false).sum;
            let vertical = LatticePath {
                y: AxisTranslation::step(q, false),
                ..LatticePath::unit()
            };
            let path = floor_monoid_product::<LatticePath<T, X, Y>, _>(
                horizontal,
                vertical,
                r.abs_diff(l) + I::Unsigned::one(),
                a.abs_diff(I::zero()),
                if upper { rem } else { -(m + I::one()) - rem }.unsigned(),
                m.abs_diff(I::zero()),
            );
            let part = LatticePath::operate(&offset, &path);
            for (row, add) in ans.iter_mut().zip(part.area) {
                for (z, w) in row.iter_mut().zip(add) {
                    *z = *z + sign * w;
                }
            }
        }
    }
    Some(ans)
}

type Constraint<I> = (I, I, I);

fn envelope<I>(mut lines: Vec<Constraint<I>>) -> Vec<(Option<I>, Constraint<I>)>
where
    I: Signed,
{
    lines.sort_unstable_by(|&(a, b, m), &(c, d, n)| {
        let order = (a * n).cmp(&(c * m)).then_with(|| (b * n).cmp(&(d * m)));
        if m < I::zero() {
            order.reverse()
        } else {
            order
        }
    });
    let mut out: Vec<(Option<I>, Constraint<I>)> = Vec::new();
    'next: for (a, b, m) in lines {
        let mut start = None;
        while let Some(&(l, (c, d, n))) = out.last() {
            let diff = a * n - c * m;
            if diff == I::zero() {
                continue 'next;
            }
            let t = b * n - d * m;
            let mut x = t.div_euclid(diff);
            if diff > I::zero() && t.rem_euclid(diff) != I::zero() {
                x += I::one();
            }
            if l < Some(x) {
                start = Some(x);
                break;
            }
            out.pop();
        }
        out.push((start, (a, b, m)));
    }
    out
}

// Translation of weighted powers and their sums on a half-open interval.
#[derive(Clone, Copy)]
struct AxisTranslation<T, const D: usize> {
    shift: [[T; D]; D],
    sum: [T; D],
}

impl<T, const D: usize> AxisTranslation<T, D>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    fn step(p: T, backward: bool) -> Self
    where
        T: Neg<Output = T> + Div<Output = T>,
    {
        let mut axis = Self::unit();
        let d = if backward { -T::one() } else { T::one() };
        let w = if backward { T::one() / p } else { p };
        for i in 0..D {
            for j in 0..=i {
                axis.shift[i][j] = if i == 0 {
                    w
                } else {
                    d * axis.shift[i - 1][j]
                        + if j > 0 {
                            axis.shift[i - 1][j - 1]
                        } else {
                            T::zero()
                        }
                };
            }
            axis.sum[i] = if backward {
                -axis.shift[i][0]
            } else if i == 0 {
                T::one()
            } else {
                T::zero()
            };
        }
        axis
    }

    fn apply(&self, v: [T; D]) -> [T; D] {
        std::array::from_fn(|i| (0..=i).fold(T::zero(), |s, j| s + self.shift[i][j] * v[j]))
    }
}

impl<T, const D: usize> Magma for AxisTranslation<T, D>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    type T = Self;

    fn operate(a: &Self, b: &Self) -> Self {
        let shift = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                (j..=i).fold(T::zero(), |s, k| s + a.shift[i][k] * b.shift[k][j])
            })
        });
        let next = a.apply(b.sum);
        Self {
            shift,
            sum: std::array::from_fn(|i| a.sum[i] + next[i]),
        }
    }
}

impl<T, const D: usize> Unital for AxisTranslation<T, D>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    fn unit() -> Self {
        Self {
            shift: std::array::from_fn(|i| {
                std::array::from_fn(|j| if i == j { T::one() } else { T::zero() })
            }),
            sum: [T::zero(); D],
        }
    }
}

impl<T, const D: usize> Associative for AxisTranslation<T, D> where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>
{
}

#[derive(Clone, Copy)]
struct LatticePath<T, const X: usize, const Y: usize> {
    x: AxisTranslation<T, X>,
    y: AxisTranslation<T, Y>,
    area: [[T; Y]; X],
}

impl<T, const X: usize, const Y: usize> Magma for LatticePath<T, X, Y>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    type T = Self;

    fn operate(a: &Self, b: &Self) -> Self {
        // Translate the second staircase and fill the rectangle underneath it.
        let rows = b.area.map(|v| a.y.apply(v));
        let cols: [_; Y] = std::array::from_fn(|j| a.x.apply(std::array::from_fn(|i| rows[i][j])));
        let widths = a.x.apply(b.x.sum);
        let area = std::array::from_fn(|i| {
            std::array::from_fn(|j| a.area[i][j] + cols[j][i] + widths[i] * a.y.sum[j])
        });
        Self {
            x: AxisTranslation::operate(&a.x, &b.x),
            y: AxisTranslation::operate(&a.y, &b.y),
            area,
        }
    }
}

impl<T, const X: usize, const Y: usize> Unital for LatticePath<T, X, Y>
where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>,
{
    fn unit() -> Self {
        Self {
            x: AxisTranslation::unit(),
            y: AxisTranslation::unit(),
            area: [[T::zero(); Y]; X],
        }
    }
}

impl<T, const X: usize, const Y: usize> Associative for LatticePath<T, X, Y> where
    T: Copy + Zero + One + Add<Output = T> + Mul<Output = T>
{
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{num::mint_basic::MInt998244353 as M, tools::Xorshift};

    #[test]
    fn test_weighted_moments() {
        let mut rng = Xorshift::default();
        assert_eq!(lattice_point_sums::<i64, _, 1, 1>(&[], 1i128, 1), None);
        for x in crate::tools::testutil::integer_cases(i8::MIN..=i8::MAX) {
            for line in [(1, 0, x), (0, 1, x), (0, x, 0)] {
                assert_eq!(lattice_point_sums::<_, _, 1, 1>(&[line], 1i128, 1), None);
            }
            if x != i8::MIN {
                for w in 0..=4 {
                    if let Some(l) = x.checked_sub(w).filter(|&l| l != i8::MIN) {
                        let lines = [(1, 0, x), (-1, 0, -l), (0, 1, 0), (0, -1, 0)];
                        assert_eq!(
                            lattice_point_sums(&lines, 1i128, 1),
                            Some([[i128::from(w) + 1]])
                        );
                    }
                }
            }
        }
        for n in 0..=12 {
            for _ in 0..50 {
                let mut lines = vec![(1, 0, 6), (-1, 0, 6), (0, 1, 6), (0, -1, 6)];
                for _ in 0..n {
                    lines.push((
                        rng.rand(9) as i64 - 4,
                        rng.rand(9) as i64 - 4,
                        rng.rand(29) as i64 - 7,
                    ));
                }
                let mut expected = [[M::zero(); 3]; 3];
                let mut count = 0i128;
                let (p, q) = (M::from(2u32), M::from(5u32));
                let weight = |v: M, e: i64| {
                    let base = if e < 0 { M::one() / v } else { v };
                    (0..e.unsigned_abs()).fold(M::one(), |a, _| a * base)
                };
                for x in -6..=6i64 {
                    for y in -6..=6i64 {
                        if lines.iter().all(|&(a, b, c)| a * x + b * y <= c) {
                            count += 1;
                            let mut u = weight(p, x) * weight(q, y);
                            for row in &mut expected {
                                let mut v = u;
                                for w in row {
                                    *w += v;
                                    v *= M::from(y);
                                }
                                u *= M::from(x);
                            }
                        }
                    }
                }
                assert_eq!(
                    lattice_point_sums(&lines, p, q),
                    Some(expected),
                    "{lines:?}"
                );
                assert_eq!(lattice_point_sums(&lines, 1i128, 1), Some([[count]]));
            }
        }
    }
}
