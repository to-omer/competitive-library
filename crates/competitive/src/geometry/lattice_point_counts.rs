use super::{Polygon, Signed, Unsigned};

impl<T> Polygon<'_, T> {
    /// Twice the unsigned area, interior lattice points and boundary lattice points.
    pub fn lattice_point_counts(&self) -> (T, T, T)
    where
        T: Signed,
    {
        let ps = self.0;
        let area = self.twice_signed_area().abs();
        let boundary: T = ps
            .iter()
            .zip(ps.iter().cycle().skip(1))
            .map(|(&a, &b)| a.re.abs_diff(b.re).gcd(a.im.abs_diff(b.im)).signed())
            .sum();
        let two = T::one() + T::one();
        (area, (area - boundary) / two + T::one(), boundary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::Complex;

    type P = Complex<i128>;

    #[test]
    fn test_lattice_points() {
        use crate::geometry::ConvexHull;
        for ps in crate::tools::testutil::grid_subsets() {
            let mut v = ConvexHull::from_points(ps.into_iter().map(|p| p * 2).collect()).into_vec();
            if v.len() < 3 {
                continue;
            }
            let (mut inside, mut boundary) = (0, 0);
            for x in -2..=2 {
                for y in -2..=2 {
                    let p = P::new(x, y);
                    let side = (0..v.len())
                        .map(|i| (v[(i + 1) % v.len()] - v[i]).cross(p - v[i]))
                        .min()
                        .unwrap();
                    inside += i128::from(side > 0);
                    boundary += i128::from(side == 0);
                }
            }
            let area = (0..v.len()).map(|i| v[i].cross(v[(i + 1) % v.len()])).sum();
            v.reverse();
            assert_eq!(Polygon(&v).lattice_point_counts(), (area, inside, boundary));
        }
    }
}
