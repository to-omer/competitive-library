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
    use crate::{geometry::Containment, num::Complex};

    type P = Complex<i128>;

    #[test]
    fn test_lattice_points() {
        use crate::geometry::ConvexHull;
        let grid: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(2 * x, 2 * y)))
            .collect();
        for mask in 0..1usize << grid.len() {
            let mut v = ConvexHull::from_points(
                (0..grid.len())
                    .filter(|&i| mask >> i & 1 != 0)
                    .map(|i| grid[i])
                    .collect(),
            )
            .into_vec();
            if v.len() < 3 {
                continue;
            }
            let (mut inside, mut boundary) = (0, 0);
            for x in -2..=2 {
                for y in -2..=2 {
                    match Polygon(&v).locate(P::new(x, y)) {
                        Containment::Inside => inside += 1,
                        Containment::Boundary => boundary += 1,
                        _ => {}
                    }
                }
            }
            let area = Polygon(&v).twice_signed_area();
            v.reverse();
            assert_eq!(Polygon(&v).lattice_point_counts(), (area, inside, boundary));
        }
    }
}
