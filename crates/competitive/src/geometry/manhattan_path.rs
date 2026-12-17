use super::{Complex, Signed};

impl<T> Complex<T> {
    /// Returns the lattice walk, including both endpoints. Step lengths must be nonnegative.
    /// The initial distance plus all step lengths and each visited coordinate must fit in T.
    pub fn manhattan_path_to(self, t: Complex<T>, steps: &[T]) -> Option<Vec<Complex<T>>>
    where
        T: Signed,
    {
        let two = T::one() + T::one();
        let mut d = (self.re - t.re).abs() + (self.im - t.im).abs();
        let mut limit = d;
        let mut distances = Vec::with_capacity(steps.len() + 1);
        distances.push(d);
        for &step in steps {
            d = (d - step).max(step - limit).max((limit + step) % two);
            limit += step;
            distances.push(d);
        }
        if d != T::zero() {
            return None;
        }
        for i in (0..steps.len()).rev() {
            distances[i] = distances[i].max((distances[i + 1] - steps[i]).abs());
        }
        let mut p = self;
        let mut path = vec![self];
        for (i, &step) in steps.iter().enumerate() {
            let a = (t.re - p.re).abs();
            let k = (distances[i] + step - distances[i + 1]) / two;
            let (dx, dy) = if k <= a {
                (k, k - step)
            } else {
                (step - (k - a), k - a)
            };
            p.re += if t.re >= p.re { dx } else { -dx };
            p.im += if t.im >= p.im { dy } else { -dy };
            path.push(p);
        }
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::exhaustive_sequences;
    use std::collections::BTreeSet;

    #[test]
    fn test_walks() {
        let s = Complex::new(i32::MIN + 12, i32::MAX - 12);
        for steps in exhaustive_sequences(0..=3, 0..=4) {
            let mut reachable = BTreeSet::from([s]);
            for &d in &steps {
                let mut next = BTreeSet::new();
                for p in reachable {
                    for x in -d..=d {
                        let y = d - i32::abs(x);
                        next.insert(p + Complex::new(x, y));
                        next.insert(p + Complex::new(x, -y));
                    }
                }
                reachable = next;
            }
            for x in -6..=6 {
                for y in -6..=6 {
                    let t = s + Complex::new(x, y);
                    let path = s.manhattan_path_to(t, &steps);
                    assert_eq!(path.is_some(), reachable.contains(&t));
                    if let Some(path) = path {
                        assert_eq!(path.len(), steps.len() + 1);
                        assert_eq!(path[0], s);
                        assert_eq!(path[steps.len()], t);
                        for (pair, &d) in path.windows(2).zip(&steps) {
                            let v = pair[1] - pair[0];
                            assert_eq!(v.re.abs() + v.im.abs(), d);
                        }
                    }
                }
            }
        }
    }
}
