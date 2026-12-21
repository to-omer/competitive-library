use super::{
    Convolve, ConvolveSteps, FormalPowerSeries, MInt, MIntConvert, MIntDotProduct,
    MemorizedFactorial, One, Signed, Zero, floor_sum_polynomial_weighted,
};

/// Mixed moments of one total degree d, indexed by the exponent of x.
/// Requires a prime modulus > d+3 and convolution support through length 2d+5.
pub struct FloorMoments<M, C = Convolve<M>>
where
    M: MIntConvert<usize>,
    C: ConvolveSteps,
{
    degree: usize,
    factorial: MemorizedFactorial<M>,
    bernoulli: Multiplier<MInt<M>, C::F>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolygonBoundary {
    Open,
    Closed,
    /// Include the point iff a displacement by (epsilon, epsilon^2) enters the interior.
    HalfOpen,
}

impl<M, C> FloorMoments<M, C>
where
    M: MIntConvert<usize> + MIntConvert<isize> + MIntDotProduct,
    C: ConvolveSteps<T = Vec<MInt<M>>>,
{
    pub fn new(degree: usize) -> Self {
        let n = degree + 3;
        assert!(n < <M as MIntConvert<usize>>::mod_into());
        let factorial = MemorizedFactorial::new(n);
        let denominator = FormalPowerSeries::<_, C>::from_vec(factorial.inv_fact[1..].to_vec());
        let bernoulli = Self::multiplier(denominator.inv(n).data);
        Self {
            degree,
            factorial,
            bernoulli,
        }
    }

    /// For 0 <= x < n and y = floor((ax+b)/m), sums p^x q^y (x+u)^k (y+v)^(d-k).
    /// Requires m > 0 and nonzero weights.
    pub fn floor_sum_polynomial(
        &self,
        n: u64,
        a: i64,
        b: i64,
        m: u64,
        [u, v]: [MInt<M>; 2],
        [p, q]: [MInt<M>; 2],
    ) -> Vec<MInt<M>> {
        let unweighted = p.is_one() && q.is_one();
        if self.degree <= if unweighted { 2 } else { 4 } {
            assert!(m > 0 && !p.is_zero() && !q.is_zero());
            let t = (b as i128).div_euclid(m as i128);
            let r = (b as i128).rem_euclid(m as i128) as u64;
            let scale = Self::power(q, t);
            let shift = v + Self::from_i128(t);
            let (r, shift, q) = if a < 0 {
                (m - 1 - r, -shift, q.inv())
            } else {
                (r, shift, q)
            };
            macro_rules! diagonal {
                ($len:literal) => {{
                    let table = floor_sum_polynomial_weighted::<_, $len, $len, _>(
                        n as u128,
                        a.unsigned_abs() as u128,
                        r as u128,
                        m as u128,
                        [u, shift],
                        [p, q],
                    );
                    (0..$len)
                        .map(|k| {
                            let j = $len - 1 - k;
                            let x = scale * table[k][j];
                            if a < 0 && j % 2 == 1 { -x } else { x }
                        })
                        .collect()
                }};
            }
            return match self.degree {
                0 => diagonal!(1),
                1 => diagonal!(2),
                2 => diagonal!(3),
                3 => diagonal!(4),
                _ => diagonal!(5),
            };
        }
        self.solve(
            n as i128,
            [a as i128, b as i128, m as i128],
            [u, u],
            [v, v + MInt::one()],
            [p, q],
        )
    }

    /// Converts a degree-d row for (X,Y) to one for (aX+bY,cX+dY).
    pub fn linear_map(
        &self,
        mut row: Vec<MInt<M>>,
        [[mut a, mut b], [mut c, mut d]]: [[MInt<M>; 2]; 2],
    ) -> Vec<MInt<M>> {
        assert_eq!(row.len(), self.degree + 1);
        let swap = a.is_zero() && b.is_zero();
        if swap {
            (a, b, c, d) = (c, d, a, b);
        }
        if a.is_zero() {
            if b.is_zero() {
                if self.degree != 0 {
                    row.fill(MInt::zero());
                }
                return row;
            }
            (a, b, c, d) = (b, a, d, c);
            row.reverse();
        }
        let shear = |mut row: Vec<_>, q: MInt<M>| {
            if !q.is_zero() {
                for (x, &f) in row.iter_mut().zip(&self.factorial.inv_fact) {
                    *x *= f;
                }
                row = self.shear(row, q);
                for (x, &f) in row.iter_mut().zip(&self.factorial.fact) {
                    *x *= f;
                }
            }
            row
        };
        let inv = a.inv();
        row = shear(row, b * inv);
        let mut scale = MInt::one();
        for x in &mut row {
            *x *= scale;
            scale *= a;
        }
        row.reverse();
        scale = MInt::one();
        let det = d - c * b * inv;
        for x in &mut row {
            *x *= scale;
            scale *= det;
        }
        row = shear(row, c * inv);
        if !swap {
            row.reverse();
        }
        row
    }

    /// The same weighted sums over lattice points of a simple polygon.
    /// Vertices (X/c,Y/c) are in cyclic order, without repeating the first.
    /// Requires |X|, |Y|, c <= 2^60, c > 0 and nonzero weights.
    pub fn lattice_point_sums(
        &self,
        vertices: &[(i64, i64)],
        c: i64,
        boundary: PolygonBoundary,
        [u, v]: [MInt<M>; 2],
        [p, q]: [MInt<M>; 2],
    ) -> Vec<MInt<M>> {
        assert!(c > 0 && !p.is_zero() && !q.is_zero());
        let c = c as i128;
        let n = vertices.len();
        let point = |i: usize| {
            let (x, y) = vertices[i % n];
            (x as i128, y as i128)
        };
        let delta = |(x, y): (i128, i128), (a, b): (i128, i128)| (a - x, b - y);
        let turn = |(a, b): (i128, i128), (x, y): (i128, i128)| a * y - b * x;
        let left = |(x, y)| y < 0 || y == 0 && x > 0;
        let lowest = (0..n).min_by_key(|&i| vertices[i]).unwrap();
        let ccw = turn(
            delta(point(lowest + n - 1), point(lowest)),
            delta(point(lowest), point(lowest + 1)),
        ) > 0;
        let vertex = |i| point(if ccw { i } else { n - i % n });
        let mut ans = vec![MInt::zero(); self.degree + 1];
        let mut add = |row: Vec<_>, scale: MInt<M>| {
            for (dst, x) in ans.iter_mut().zip(row) {
                *dst += x * scale;
            }
        };
        let one = MInt::one();
        for i in 0..n {
            let (start, end) = (vertex(i), vertex(i + 1));
            let edge = delta(start, end);
            if edge.0 != 0 {
                let (l, r, sign) = if start.0 < end.0 {
                    (start, end, -one)
                } else {
                    (end, start, one)
                };
                let (dx, dy) = delta(l, r);
                let x = -(-l.0).div_euclid(c);
                let len = -(-r.0).div_euclid(c) - x;
                if len > 0 {
                    // Signed vertical antiderivative at x+epsilon, y+epsilon^2.
                    let m = c * dx;
                    let b = l.1 * dx + (c * x - l.0) * dy + m - 1 + i128::from(dy > 0);
                    let row =
                        self.solve(len, [c * dy, b, m], [u + Self::from_i128(x)], [v], [p, q]);
                    add(row, sign * Self::power(p, x));
                }
            }
            if boundary == PolygonBoundary::HalfOpen {
                continue;
            }
            let closed = boundary == PolygonBoundary::Closed;
            let sign = if closed { one } else { -one };
            if left(edge) != closed {
                let (dx, dy) = edge;
                let bezout = dx.extgcd(dy);
                let g = bezout.g as i128;
                let (a, b) = (dx / g, dy / g);
                // On the primitive edge, at most one residue class mod c is integral.
                let k = (-start.0 * bezout.x - start.1 * bezout.y - 1).rem_euclid(c) + 1;
                let (x, y) = (start.0 + k * a, start.1 + k * b);
                if k < g && x % c == 0 && y % c == 0 {
                    let len = (g - 1 - k) / c + 1;
                    let z = Self::power(p, a) * Self::power(q, b);
                    let bern = self.weighted_bernoulli(z);
                    let ends = self.ends(
                        [MInt::zero()],
                        len,
                        bern.as_ref().unwrap_or(&self.bernoulli),
                    );
                    let factor = Self::power(z, len);
                    let row = (0..=self.degree)
                        .map(|j| {
                            self.factorial.fact[j]
                                * (factor * ends[0][1][j + 1] - ends[0][0][j + 1])
                        })
                        .collect();
                    let matrix = [
                        [Self::from_i128(a), u + Self::from_i128(x / c)],
                        [Self::from_i128(b), v + Self::from_i128(y / c)],
                    ];
                    add(
                        self.linear_map(row, matrix),
                        sign * Self::power(p, x / c) * Self::power(q, y / c),
                    );
                }
            }
            if start.0 % c == 0 && start.1 % c == 0 {
                let incoming = delta(vertex(i + n - 1), start);
                let included = if turn(incoming, edge) >= 0 {
                    left(incoming) && left(edge)
                } else {
                    left(incoming) || left(edge)
                };
                if included != closed {
                    let (x, y) = (start.0 / c, start.1 / c);
                    let mut row = vec![one; self.degree + 1];
                    let mut power = sign * Self::power(p, x) * Self::power(q, y);
                    for t in &mut row {
                        *t = power;
                        power *= u + Self::from_i128(x);
                    }
                    power = one;
                    for t in row.iter_mut().rev() {
                        *t *= power;
                        power *= v + Self::from_i128(y);
                    }
                    add(row, one);
                }
            }
        }
        ans
    }

    fn from_i128(x: i128) -> MInt<M> {
        MInt::from(x.rem_euclid(<M as MIntConvert<usize>>::mod_into() as i128) as usize)
    }

    fn power(base: MInt<M>, exp: i128) -> MInt<M> {
        if base.is_one() {
            return base;
        }
        let order = <M as MIntConvert<usize>>::mod_into() - 1;
        base.pow(exp.rem_euclid(order as i128) as usize)
    }

    // N=1 integrates a column. N=2 takes the weighted difference at v+1 and v.
    fn solve<const N: usize>(
        &self,
        mut n: i128,
        [mut a, mut b, mut m]: [i128; 3],
        mut u: [MInt<M>; N],
        mut v: [MInt<M>; N],
        [mut p, mut q]: [MInt<M>; 2],
    ) -> Vec<MInt<M>> {
        assert!(m > 0 && !p.is_zero() && !q.is_zero());
        let q0 = q;
        let unweighted = p.is_one() && q.is_one();
        let mut frames = Vec::new();
        while n > 0 {
            let mut quot = a.div_euclid(m);
            let mut r = a.rem_euclid(m);
            let t = b.div_euclid(m);
            let mut s = b.rem_euclid(m);
            // Round to the nearest quotient. For a negative remainder reflect
            // the y axis using B_j^z(-x) = (-1)^j B_j^(1/z)(x+1)/z.
            let reflect = r > m - r;
            if reflect {
                quot += 1;
                r = m - r;
                s = m - 1 - s;
            }
            let h = ((r as u128 * (n - 1) as u128 + s as u128) / m as u128) as i128;
            let slope = Self::from_i128(quot);
            let shift = Self::from_i128(t);
            let pos = std::array::from_fn(|i| {
                let y = v[i] + shift - slope * u[i];
                if reflect { MInt::one() - y } else { y }
            });
            let base = p * Self::power(q, quot);
            let factor = Self::power(q, t - i128::from(reflect));
            if reflect && !q.is_one() {
                q = q.inv();
            }
            let corner = Self::power(base, n) * Self::power(q, h);
            frames.push((n, h, u, pos, q, slope, factor, corner, reflect));
            (n, a, b, m) = (h, m, m - s + r - 1, r);
            (u, v) = (pos, u);
            (p, q) = (q, base);
        }
        let d = self.degree;
        let mut row = vec![MInt::zero(); d + 2];
        let mut next = None;
        let mut kernel = self.weighted_bernoulli(q);
        for (n, h, u, pos, q, slope, factor, corner, reflect) in frames.into_iter().rev() {
            let x = self.ends(u, n, kernel.as_ref().unwrap_or(&self.bernoulli));
            kernel = self.weighted_bernoulli(q);
            let y = next
                .take()
                .unwrap_or_else(|| self.ends(pos, h, kernel.as_ref().unwrap_or(&self.bernoulli)));
            // The parent's x base is q or 1/q. B^(1/q)(z) = B^q(-z) - z.
            if reflect && let Some(mut bern) = kernel.take() {
                for x in bern.poly.iter_mut().skip(1).step_by(2) {
                    *x = -*x;
                }
                bern.poly[1] -= MInt::one();
                kernel = Some(Self::multiplier(bern.poly));
            }
            // Store k! Q[k,d+1-k], using z exp(vz)/(q exp(z)-1) on the y axis.
            // Reflecting the missing staircase subtracts the child's transposed row.
            for k in 0..=d + 1 {
                let l = d + 1 - k;
                let boundary =
                    |i: usize| corner * x[i][1][k + 1] * y[i][1][l] - x[i][0][k + 1] * y[i][0][l];
                let mut val = if N == 1 {
                    boundary(0)
                } else {
                    q0 * boundary(1) - boundary(0)
                };
                if l > 0 {
                    val -= row[l - 1] * self.factorial.inv_fact[l - 1];
                }
                let f = if reflect && l % 2 == 1 {
                    -factor
                } else {
                    factor
                };
                row[l] = val * self.factorial.fact[k] * f;
            }
            row = self.shear(row, slope);
            row.reverse();
            if unweighted {
                next = Some(x);
            }
        }
        row.truncate(d + 1);
        for (x, &f) in row.iter_mut().rev().zip(&self.factorial.fact) {
            *x *= f;
        }
        row
    }

    fn weighted_bernoulli(&self, base: MInt<M>) -> Option<Multiplier<MInt<M>, C::F>> {
        (!base.is_one()).then(|| {
            let mut den = self.factorial.inv_fact[..self.degree + 2].to_vec();
            for t in &mut den {
                *t *= base;
            }
            den[0] -= MInt::one();
            let mut inv = FormalPowerSeries::<_, C>::from_vec(den)
                .inv(self.degree + 2)
                .data;
            inv.insert(0, MInt::zero());
            Self::multiplier(inv)
        })
    }

    fn ends<const N: usize>(
        &self,
        pos: [MInt<M>; N],
        len: i128,
        bern: &Multiplier<MInt<M>, C::F>,
    ) -> [[Vec<MInt<M>>; 2]; N] {
        let len = Self::from_i128(len);
        pos.map(|x| {
            [x, x + len].map(|s| {
                if s.is_zero() {
                    bern.poly.clone()
                } else {
                    Self::product(self.exponential_series(s, self.degree + 3), bern)
                }
            })
        })
    }

    fn exponential_series(&self, q: MInt<M>, n: usize) -> Vec<MInt<M>> {
        let mut p = MInt::one();
        self.factorial.inv_fact[..n]
            .iter()
            .map(|&f| {
                let x = p * f;
                p *= q;
                x
            })
            .collect()
    }

    fn shear(&self, row: Vec<MInt<M>>, q: MInt<M>) -> Vec<MInt<M>> {
        if q.is_zero() {
            return row;
        }
        let kernel = Self::multiplier(self.exponential_series(q, row.len()));
        Self::product(row, &kernel)
    }

    fn multiplier(poly: Vec<MInt<M>>) -> Multiplier<MInt<M>, C::F> {
        let n = poly.len();
        let mut size = (2 * n - 1).next_power_of_two();
        if C::CYCLIC && 2 * n - 1 - size / 2 <= n.isqrt() {
            size /= 2;
        }
        let spectrum = (n > 23).then(|| (size, C::transform(poly.clone(), size)));
        Multiplier { poly, spectrum }
    }

    fn product(mut row: Vec<MInt<M>>, kernel: &Multiplier<MInt<M>, C::F>) -> Vec<MInt<M>> {
        let n = row.len();
        let coeff = |a: &[MInt<M>], i| M::dot_product_rev(&a[..=i], &kernel.poly[..=i]);
        let Some((size, spec)) = &kernel.spectrum else {
            for i in (0..n).rev() {
                row[i] = coeff(&row, i);
            }
            return row;
        };
        // A short cyclic transform can only wrap into this prefix.
        let wrap = (2 * n - 1).saturating_sub(*size);
        let low: Vec<_> = (0..wrap).map(|i| coeff(&row, i)).collect();
        let mut f = C::transform(row, *size);
        C::multiply(&mut f, spec);
        let mut row = C::inverse_transform(f, n);
        row[..wrap].copy_from_slice(&low);
        row
    }
}

struct Multiplier<T, F> {
    poly: Vec<T>,
    spectrum: Option<(usize, F)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        num::montgomery::{MInt998244353 as Z, Modulo998244353},
        tools::Xorshift,
    };

    fn weight(z: Z, n: i128) -> Z {
        z.pow(n.rem_euclid(998244352) as usize)
    }

    fn add_point(row: &mut [Z], x: Z, y: Z, w: Z) {
        let d = row.len() - 1;
        for (k, t) in row.iter_mut().enumerate() {
            *t += w * x.pow(k) * y.pow(d - k);
        }
    }

    #[test]
    fn test_floor_sum_polynomial() {
        let mut rng = Xorshift::default();
        let one = Z::one();
        for d in (0..=9).chain([
            15, 16, 19, 20, 21, 22, 30, 31, 32, 61, 62, 63, 64, 127, 128, 256,
        ]) {
            let moments = FloorMoments::<Modulo998244353>::new(d);
            for (n, a, b, m) in [
                (0, 0, 0, 1),
                (1, i64::MIN, i64::MAX, 1),
                (11, 0, -37, 9),
                (23, i64::MAX, i64::MIN, u64::MAX),
                (32, -13, -8, 21),
                (7, 5, 7, 998244353),
            ]
            .into_iter()
            .chain(
                (0..if d < 10 { 64 } else { 3 })
                    .map(|_| rng.random((0..32u64, -75..75i64, -75..75i64, 1..64u64))),
            ) {
                for [p, q] in [
                    [one, one],
                    [Z::from(2), Z::from(3)],
                    [-one, -one],
                    [one, -one],
                ] {
                    let [u, v] = [Z::from(-3), Z::from(7)];
                    let mut want = vec![Z::zero(); d + 1];
                    for i in 0..n {
                        let y = (a as i128 * i as i128 + b as i128).div_euclid(m as i128);
                        add_point(
                            &mut want,
                            Z::from(i) + u,
                            Z::from(y.rem_euclid(998244353) as i64) + v,
                            p.pow(i as usize) * weight(q, y),
                        );
                    }
                    assert_eq!(
                        moments.floor_sum_polynomial(n, a, b, m, [u, v], [p, q]),
                        want
                    );
                }
            }
            let n = u64::MAX;
            let got = moments.floor_sum_polynomial(n, 1, 0, 1, [Z::zero(); 2], [one; 2]);
            let short =
                moments.floor_sum_polynomial(n % 998244353, 1, 0, 1, [Z::zero(); 2], [one; 2]);
            assert_eq!(got, short);
        }
    }

    #[test]
    fn test_linear_map() {
        let mut rng = Xorshift::default();
        for d in (0..=10).chain([31, 64, 96, 128, 255]) {
            let moments = FloorMoments::<Modulo998244353>::new(d);
            let mut row = vec![Z::zero(); d + 1];
            let (x, y) = (Z::from(7), Z::from(-11));
            add_point(&mut row, x, y, Z::one());
            for mat in
                [
                    [[0, 0], [0, 0]],
                    [[0, 0], [2, 3]],
                    [[0, 2], [4, 5]],
                    [[1, 2], [3, 6]],
                    [[1, 0], [13, -17]],
                ]
                .into_iter()
                .chain((0..128).map(|_| {
                    std::array::from_fn(|_| std::array::from_fn(|_| rng.random(-50..=50)))
                }))
            {
                let mat @ [[a, b], [c, d]] = mat.map(|r| r.map(Z::from));
                let mut want = vec![Z::zero(); row.len()];
                add_point(&mut want, a * x + b * y, c * x + d * y, Z::one());
                assert_eq!(moments.linear_map(row.clone(), mat), want);
            }
        }
    }

    #[test]
    fn test_lattice_point_sums() {
        let mut rng = Xorshift::default();
        let one = Z::one();
        for mut vertices in [
            vec![(-6, -6), (0, -6), (6, -6), (6, 6), (0, 0), (-6, 6)],
            vec![
                (-6, -3),
                (0, 6),
                (6, -3),
                (3, 0),
                (3, -6),
                (-3, -6),
                (-3, 0),
            ],
            vec![(-6, -6), (6, -6), (6, 6), (-6, 6)],
            vec![(-6, 0), (0, -6), (6, 0), (0, 6)],
        ] {
            for c in 1..=7 {
                for rule in [
                    PolygonBoundary::Open,
                    PolygonBoundary::Closed,
                    PolygonBoundary::HalfOpen,
                ] {
                    let mut points = vec![];
                    for x in -6..=6 {
                        for y in -6..=6 {
                            let mut inside = false;
                            let mut boundary = false;
                            for (&(ax, ay), &(bx, by)) in
                                vertices.iter().zip(vertices.iter().cycle().skip(1))
                            {
                                let cross = (bx - ax) * (y * c - ay) - (by - ay) * (x * c - ax);
                                boundary |= cross == 0
                                    && (x * c - ax) * (x * c - bx) + (y * c - ay) * (y * c - by)
                                        <= 0;
                                if (ay > y * c) != (by > y * c)
                                    && (cross > 0 || cross == 0 && by < ay) == (by > ay)
                                {
                                    inside = !inside;
                                }
                            }
                            if match rule {
                                PolygonBoundary::Closed => inside || boundary,
                                PolygonBoundary::Open => inside && !boundary,
                                PolygonBoundary::HalfOpen => inside,
                            } {
                                points.push((x, y));
                            }
                        }
                    }
                    for d in [0, 1, 4, 9, 64] {
                        let moments = FloorMoments::<Modulo998244353>::new(d);
                        for [p, q] in [[one, one], [Z::from(3), Z::from(7)]] {
                            let [u, v] = [Z::from(rng.rand(10)), Z::from(rng.rand(10))];
                            let mut want = vec![Z::zero(); d + 1];
                            for &(x, y) in &points {
                                add_point(
                                    &mut want,
                                    Z::from(x) + u,
                                    Z::from(y) + v,
                                    weight(p, x as i128) * weight(q, y as i128),
                                );
                            }
                            for _ in 0..2 {
                                assert_eq!(
                                    moments.lattice_point_sums(&vertices, c, rule, [u, v], [p, q]),
                                    want,
                                    "{vertices:?} {c} {rule:?}"
                                );
                                vertices.reverse();
                            }
                        }
                    }
                }
            }
        }
    }
}
