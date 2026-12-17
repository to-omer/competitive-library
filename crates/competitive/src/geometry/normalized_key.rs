use super::{Complex, Line, Signed, Unsigned, Zero};

impl<T> Complex<T>
where
    T: Signed,
{
    /// The shortest integer vector in this direction, or None for zero.
    pub fn primitive_direction(self) -> Option<Self> {
        let d = self.re.abs_diff(T::zero()).gcd(self.im.abs_diff(T::zero()));
        if d == T::Unsigned::zero() {
            return None;
        }
        // |MIN| is one larger than MAX.
        Some(if d > T::maximum().unsigned() {
            self.map(T::signum)
        } else {
            self / d.signed()
        })
    }

    /// A common key for parallel nonzero vectors, irrespective of orientation.
    pub fn slope_key(self) -> Option<Self> {
        let v = self.primitive_direction()?;
        let reverse = v.re < T::zero() || v.re == T::zero() && v.im < T::zero();
        if reverse && v.re != T::minimum() && v.im != T::minimum() {
            Some(-v)
        } else {
            Some(v)
        }
    }
}

impl<T> Line<T>
where
    T: Signed,
{
    /// Primitive direction and signed offset, or None for coincident endpoints.
    /// Products of direction components with absolute coordinates and their difference must fit in T.
    pub fn normalized_key(&self) -> Option<(Complex<T>, T)> {
        let d = (self.p2 - self.p1).slope_key()?;
        Some((d, d.cross(self.p1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::LineSegment;

    #[test]
    fn test_normalized_keys() {
        let points: Vec<_> = (-2i32..=2)
            .flat_map(|x| (-2i32..=2).map(move |y| Complex::new(x, y)))
            .collect();
        let mut keys = Vec::new();
        for &a in &points {
            for &b in &points {
                let v = b - a;
                let direction = v.primitive_direction();
                let slope = v.slope_key();
                let line = Line::new(a, b).normalized_key();
                let segment = LineSegment::new(a, b).ordered_endpoints();
                assert_eq!(direction.is_none(), a == b);
                assert_eq!(slope.is_none(), a == b);
                assert_eq!(line.is_none(), a == b);
                assert_eq!(segment, (a.min(b), a.max(b)));
                if let Some(u) = direction {
                    assert_eq!(u.re.abs_diff(0).gcd(u.im.abs_diff(0)), 1);
                    assert_eq!(u.cross(v), 0);
                    assert!(u.dot(v) > 0);
                    keys.push((a, b, direction, slope, line, segment));
                }
            }
        }
        for &(a, b, u, s, l, e) in &keys {
            for &(c, d, v, t, m, f) in &keys {
                let parallel = (b - a).cross(d - c) == 0;
                assert_eq!(u == v, parallel && (b - a).dot(d - c) > 0);
                assert_eq!(s == t, parallel);
                assert_eq!(l == m, parallel && (b - a).cross(c - a) == 0);
                assert_eq!(e == f, (a == c && b == d) || (a == d && b == c));
            }
        }
        for x in i8::MIN..=i8::MAX {
            for y in i8::MIN..=i8::MAX {
                let v = Complex::new(x, y);
                let (a, b) = (i128::from(x), i128::from(y));
                let (mut g, mut r) = (a.abs(), b.abs());
                while r != 0 {
                    (g, r) = (r, g % r);
                }
                let expected = (g != 0).then(|| Complex::new(a / g, b / g));
                assert_eq!(v.primitive_direction().map(|p| p.map(i128::from)), expected);
                assert_eq!(
                    v.slope_key().map(|p| p.map(i128::from)),
                    expected.map(
                        |p| if p < Complex::new(0, 0) && p.re != -128 && p.im != -128 {
                            -p
                        } else {
                            p
                        }
                    )
                );
            }
        }
    }
}
