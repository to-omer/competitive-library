use super::{Ccwable, Complex, Containment, Float, Line, LineSegment, Signed, TotalOrd, Zero};
use std::{
    cmp::Ordering,
    ops::{Add, Mul, Neg, Sub},
};

/// Counterclockwise vertices from the least `(x, y)`, without collinear intermediates.
#[derive(Clone, Debug, PartialEq)]
pub struct ConvexHull<T> {
    ps: Vec<Complex<T>>,
}

impl<T> ConvexHull<T> {
    pub fn from_points(ps: Vec<Complex<T>>) -> Self
    where
        T: Copy + PartialOrd + Zero + Sub<Output = T> + Mul<Output = T>,
    {
        Self {
            ps: build_hull::<_, false>(ps),
        }
    }

    /// Points must be distinct and in lexicographic order.
    pub fn from_sorted_points(
        points: impl DoubleEndedIterator<Item = Complex<T>> + ExactSizeIterator + Clone,
    ) -> Self
    where
        T: Copy + PartialOrd + Zero + Sub<Output = T> + Mul<Output = T>,
    {
        Self {
            ps: sorted_hull::<_, false>(points),
        }
    }

    pub fn as_slice(&self) -> &[Complex<T>] {
        &self.ps
    }

    pub fn into_vec(self) -> Vec<Complex<T>> {
        self.ps
    }

    pub fn scale(&mut self, factor: T)
    where
        T: Copy + PartialOrd + Zero + Mul<Output = T>,
    {
        if factor == T::zero() {
            self.ps.truncate(1);
        }
        for p in &mut self.ps {
            *p *= factor;
        }
        if factor < T::zero()
            && let Some(first) = (0..self.ps.len()).min_by_key(|&i| TotalOrd(self.ps[i]))
        {
            self.ps.rotate_left(first);
        }
    }

    pub fn translate(&mut self, by: Complex<T>)
    where
        T: Copy + Add<Output = T>,
    {
        for p in &mut self.ps {
            *p += by;
        }
    }

    /// Squared diameter; `None` for an empty hull.
    pub fn squared_diameter(&self) -> Option<T>
    where
        T: Copy + PartialOrd + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        self.diameter_pair().map(|(a, b)| (a - b).norm())
    }

    pub fn diameter_pair(&self) -> Option<(Complex<T>, Complex<T>)>
    where
        T: Copy + PartialOrd + Zero + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
    {
        let ps = self.as_slice();
        if ps.is_empty() {
            return None;
        }
        let n = ps.len();
        let mut i = (0..n).max_by_key(|&i| TotalOrd(ps[i].re)).unwrap();
        let mut j = 0;
        let mut res = (ps[i] - ps[j]).norm();
        let mut pair = (ps[i], ps[j]);
        for _ in 0..n {
            let (ni, nj) = ((i + 1) % n, (j + 1) % n);
            if (ps[ni] - ps[i]).cross(ps[nj] - ps[j]) < T::zero() {
                i = ni;
            } else {
                j = nj;
            }
            let d = (ps[i] - ps[j]).norm();
            if res < d {
                res = d;
                pair = (ps[i], ps[j]);
            }
        }
        Some(pair)
    }

    /// Indices of a maximum-area triangle in O(n).
    pub fn max_area_triangle(&self) -> Option<[usize; 3]>
    where
        T: Copy + Ord + Zero + Sub<Output = T> + Mul<Output = T>,
    {
        let n = self.ps.len();
        if n < 3 {
            return None;
        }
        let p = |i: usize| self.ps[i % n];
        let edge = |i| p(i + 1) - p(i);
        let (mut a, mut b, mut c) = (2, 0, 1);
        let mut best = (T::zero(), [0, 1, 2]);
        while b < n {
            if c == b + n - 1 {
                b += 1;
                continue;
            }
            let d = p(c) - p(b);
            a = a.max(c + 1);
            while a + 1 < b + n && d.cross(edge(a)) >= T::zero() {
                a += 1;
            }
            let area = d.cross(p(a) - p(b));
            if best.0 < area {
                best = (area, [b, c % n, a % n]);
            }
            // Jin's Rotate-and-Kill: compare a's height to the intersection
            // of the two translated outgoing edge rays, without division.
            let (u, v) = (edge(b), edge(c));
            if area * u.cross(v) <= u.cross(d) * d.cross(v) {
                b += 1;
            } else {
                c += 1;
            }
        }
        Some(best.1)
    }

    pub fn minkowski_sum(&self, other: &Self) -> Self
    where
        T: Copy
            + PartialOrd
            + Zero
            + Add<Output = T>
            + Sub<Output = T>
            + Mul<Output = T>
            + Neg<Output = T>,
    {
        let (ps, qs) = (&self.ps, &other.ps);
        if ps.is_empty() || qs.is_empty() {
            return Self { ps: Vec::new() };
        }
        if ps.len() == 1 || qs.len() == 1 {
            let (point, poly) = if ps.len() == 1 {
                (ps[0], other)
            } else {
                (qs[0], self)
            };
            let mut sum = poly.clone();
            sum.translate(point);
            return sum;
        }
        let mut result = Vec::with_capacity(ps.len() + qs.len());
        let (mut i, mut j) = (0, 0);
        while i < ps.len() || j < qs.len() {
            result.push(ps[i % ps.len()] + qs[j % qs.len()]);
            let ordering = if i == ps.len() {
                Ordering::Greater
            } else if j == qs.len() {
                Ordering::Less
            } else {
                let a = ps[(i + 1) % ps.len()] - ps[i];
                let b = qs[(j + 1) % qs.len()] - qs[j];
                (-a.rotate90()).cmp_by_arg(-b.rotate90())
            };
            match ordering {
                Ordering::Less => i += 1,
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
            }
        }
        Self { ps: result }
    }
}

impl<T> ConvexHull<T>
where
    T: Ccwable + PartialOrd,
{
    pub fn locate(&self, p: Complex<T>) -> Containment {
        use Containment::*;
        let ps = &self.ps;
        let Some(&o) = ps.first() else {
            return Outside;
        };
        if ps.len() == 1 {
            return if o == p { Boundary } else { Outside };
        }
        let side = |a: Complex<T>, b: Complex<T>| (b - a).cross(p - a).approx_cmp(&T::zero());
        let ends = [ps[1], ps[ps.len() - 1]];
        for (i, b) in ends.into_iter().enumerate() {
            let d = side(o, b);
            if d.is_eq() {
                return if LineSegment::new(o, b).contains(p) {
                    Boundary
                } else {
                    Outside
                };
            }
            if d.is_gt() != (i == 0) {
                return Outside;
            }
        }
        let i = ps[1..].partition_point(|&b| !side(o, b).is_lt());
        match side(ps[i], ps[i + 1]) {
            Ordering::Less => Outside,
            Ordering::Equal => Boundary,
            Ordering::Greater => Inside,
        }
    }

    pub fn min_dot_product_index(&self, d: Complex<T>) -> Option<usize> {
        self.extreme_index(|a, b| a.dot(d) < b.dot(d))
    }

    pub fn max_dot_product_index(&self, d: Complex<T>) -> Option<usize> {
        self.extreme_index(|a, b| a.dot(d) > b.dot(d))
    }

    /// Inclusive endpoints of the counterclockwise chain visible from an exterior point.
    pub fn visible_range(&self, p: Complex<T>) -> Option<(usize, usize)> {
        if self.locate(p) != Containment::Outside {
            return None;
        }
        if let &[a, b] = self.ps.as_slice()
            && (b - a).cross(p - a).approx_eq(&T::zero())
        {
            let i = usize::from(b < p);
            return Some((i, i));
        }
        let mut a = self.extreme_index(|x, y| (x - p).cross(y - p) < T::zero())?;
        let mut b = self.extreme_index(|x, y| (x - p).cross(y - p) > T::zero())?;
        let n = self.ps.len();
        let prev = (a + n - 1) % n;
        let next = (b + 1) % n;
        if (self.ps[a] - p).cross(self.ps[prev] - p) == T::zero() {
            a = prev;
        }
        if (self.ps[b] - p).cross(self.ps[next] - p) == T::zero() {
            b = next;
        }
        Some((a, b))
    }

    /// None denotes an entire edge on the line.
    pub fn count_boundary_intersections(&self, line: &Line<T>) -> Option<usize>
    where
        T: Neg<Output = T>,
    {
        let d = line.direction().rotate90();
        let ps = &self.ps;
        let Some(i) = self.min_dot_product_index(d) else {
            return Some(0);
        };
        let j = self.max_dot_product_index(d).unwrap();
        let side = |i: usize| (ps[i] - line.p1).dot(d).approx_cmp(&T::zero());
        if side(i).is_gt() || side(j).is_lt() {
            return Some(0);
        }
        for k in [i, j] {
            if side(k).is_eq() {
                let n = ps.len();
                return if n > 1 && (side((k + 1) % n).is_eq() || side((k + n - 1) % n).is_eq()) {
                    None
                } else {
                    Some(1)
                };
            }
        }
        Some(usize::from(ps.len() > 2) + 1)
    }

    /// The two outer and two crossing tangents, as pairs of vertex indices.
    /// O(log n + log m). Returns None for intersecting hulls or fewer than three
    /// vertices.
    pub fn common_tangents(&self, other: &Self) -> Option<[(usize, usize); 4]>
    where
        T: Signed,
    {
        let (n, m) = (self.ps.len(), other.ps.len());
        if n < 3 || m < 3 {
            return None;
        }
        let a = |i: usize| self.ps[i % n];
        let b = |j: usize| other.ps[j % m];
        let i = self.extreme_index(|p, q| p > q)?;
        let j = other.extreme_index(|p, q| p > q)?;
        let axis = if a(i).re < b(0).re {
            Complex::new(T::one(), T::zero())
        } else if b(j).re < a(0).re {
            Complex::new(-T::one(), T::zero())
        } else if let Some(d) = separating_normal(n - i, |k| -a(k + i), j, b) {
            d
        } else {
            -separating_normal(m - j, |k| -b(k + j), i, a)?
        };
        let extremes = |h: &Self| {
            let key = |v: Complex<T>| (v.dot(axis), axis.cross(v));
            (
                h.extreme_index(|p, q| key(p) < key(q)).unwrap(),
                h.extreme_index(|p, q| key(p) > key(q)).unwrap(),
            )
        };
        let ((al, ar), (bl, br)) = (extremes(self), extremes(other));
        let split = b(bl).dot(axis);
        if a(ar).dot(axis) >= split {
            return None;
        }
        let mut out = [(0, 0); 4];
        for side in 0..2 {
            let upper = side == 1;
            let chain = |n: usize, l: usize, r: usize| {
                let step = if upper { n - 1 } else { 1 };
                let len = if upper {
                    (l + n - r) % n
                } else {
                    (r + n - l) % n
                };
                (move |i: usize| (l + step * i) % n, len)
            };
            let (f, nx) = chain(n, al, ar);
            let (g, ny) = chain(m, bl, br);
            let (mut l, mut r, mut s, mut t) = (0, nx, 0, ny);
            let sign = if upper { T::one() } else { -T::one() };
            while l < r || s < t {
                let i = l.midpoint(r);
                let j = s.midpoint(t);
                let (p, q, u, v) = (a(f(i)), a(f((i + 1).min(r))), b(g(j)), b(g((j + 1).min(t))));
                let d = (q - p).cross(u - p) * sign;
                if d > T::zero() {
                    r = i;
                } else if (u - q).cross(v - q) * sign > T::zero() {
                    s = j + 1;
                } else if l == r {
                    t = j;
                } else if s == t {
                    l = i + 1;
                } else {
                    let e = (p - q).cross(v - q) * sign;
                    if d + e == T::zero()
                        || d * (v.dot(axis) - split) + e * (u.dot(axis) - split) < T::zero()
                    {
                        l = i + 1;
                    } else {
                        t = j;
                    }
                }
            }
            out[side] = (f(l), g(s));
            let (f, nx) = chain(n, ar, al);
            let (i, j) = slope_pair(nx + 1, |i| -a(f(i)), ny + 1, |j| b(g(j)), upper);
            out[side + 2] = (f(i), g(j));
        }
        Some(out)
    }

    fn extreme_index(&self, better: impl Fn(Complex<T>, Complex<T>) -> bool) -> Option<usize> {
        let n = self.ps.len();
        if n == 0 {
            return None;
        }
        let (mut l, mut m, mut r) = (0, n, 2 * n);
        while r - l > 2 {
            let a = l.midpoint(m);
            let b = m + (r - m).div_ceil(2);
            if better(self.ps[a % n], self.ps[m % n]) {
                r = m;
                m = a;
            } else if better(self.ps[b % n], self.ps[m % n]) {
                l = m;
                m = b;
            } else {
                l = a;
                r = b;
            }
        }
        Some(m % n)
    }
}

impl<T> ConvexHull<T>
where
    T: Float + Ccwable,
{
    /// Minimum and maximum area over all orientations of a bounding rectangle.
    pub fn enclosing_rectangle_areas(&self) -> Option<(T, T)> {
        let ps = &self.ps;
        let n = ps.len();
        if n == 0 {
            return None;
        }
        let two = T::one() + T::one();
        if n <= 2 {
            return Some((T::zero(), (ps[n - 1] - ps[0]).norm() / two));
        }
        let (mut min, mut max) = (T::INFINITY, T::zero());
        let mut support = [0; 3];
        for i in 0..n {
            let b = ps[(i + 1) % n];
            let edge = b - ps[i];
            for (k, d) in [edge, edge.rotate90(), -edge].into_iter().enumerate() {
                let j = &mut support[k];
                if i == 0 {
                    *j = (0..n).max_by_key(|&x| TotalOrd(ps[x].dot(d))).unwrap();
                }
                while (ps[(*j + 1) % n] - ps[*j]).dot(d) >= T::zero() {
                    *j = (*j + 1) % n;
                }
            }
            let [r, u, l] = support;
            let w = ps[r] - ps[l];
            let h = ps[u] - b;
            min = min.min(w.dot(edge) * edge.cross(h) / edge.norm());
            // Maximize (w · d)(d × h) for a unit vector d between support changes.
            max = max.max((w.cross(h) + w.abs() * h.abs()) / two);
        }
        Some((min, max))
    }

    pub fn distance(&self, other: &Self) -> Option<T> {
        let mut neg = other.clone();
        neg.scale(-T::one());
        let hull = self.minkowski_sum(&neg);
        let origin = Complex::zero();
        if hull.locate(origin) != Containment::Outside {
            return Some(T::zero());
        }
        let ps = hull.as_slice();
        ps.iter()
            .zip(ps.iter().cycle().skip(1))
            .map(|(&a, &b)| LineSegment::new(a, b).distance_to_point(origin))
            .reduce(T::min)
    }
}

/// All distinct boundary points, counterclockwise or lexicographic for a segment.
pub fn convex_hull_boundary<T>(ps: Vec<Complex<T>>) -> Vec<Complex<T>>
where
    T: Copy + PartialOrd + Zero + Sub<Output = T> + Mul<Output = T>,
{
    build_hull::<_, true>(ps)
}

/// Lower envelope of the data supported by lines of integer slope.
pub fn lower_integer_hull<T>(mut ps: Vec<Complex<T>>) -> Vec<Complex<T>>
where
    T: Signed,
{
    ps.sort_unstable();
    ps.dedup_by_key(|p| p.re);
    if ps.len() < 2 {
        return ps;
    }
    let mut lower: Vec<Complex<T>> = Vec::new();
    for p in ps {
        while lower.len() >= 2 {
            let n = lower.len();
            let (a, b) = (lower[n - 2], lower[n - 1]);
            if (b - a).cross(p - a) > T::zero() {
                break;
            }
            lower.pop();
        }
        lower.push(p);
    }
    let mut lines: Vec<(T, T)> = Vec::new();
    for (&a, &b) in lower.iter().zip(&lower[1..]) {
        let d = b - a;
        let floor = d.im.div_euclid(d.re);
        let ceil = -(-d.im).div_euclid(d.re);
        for (s, p) in [(floor, a), (ceil, b)] {
            let y = p.im - s * p.re;
            if let Some((u, v)) = lines.last_mut()
                && s <= *u
            {
                if s == *u {
                    *v = (*v).min(y);
                }
            } else {
                lines.push((s, y));
            }
        }
    }
    let mut ans = vec![lower[0]];
    for (&(a, b), &(c, d)) in lines.iter().zip(&lines[1..]) {
        let x = (b - d) / (c - a);
        if ans.last().unwrap().re < x {
            ans.push(Complex::new(x, a * x + b));
        }
    }
    let end = *lower.last().unwrap();
    if ans.last() != Some(&end) {
        ans.push(end);
    }
    ans
}

/// Lower lattice hull of a convex epigraph through x = right. Start at the lowest
/// feasible point of its column. For an exterior point q, candidate(q,d) returns
/// any positive k with q+k*d feasible, or None if the ray misses the lattice region.
pub fn lower_lattice_hull<T>(
    mut p: Complex<T>,
    right: T,
    inside: impl Fn(Complex<T>) -> bool,
    candidate: impl Fn(Complex<T>, Complex<T>) -> Option<T>,
) -> Vec<Complex<T>>
where
    T: Signed,
{
    let one = T::one();
    let valid = |q: Complex<T>| q.re <= right && inside(q);
    let run = |q: Complex<T>, d: Complex<T>| {
        let (mut lo, mut hi) = (T::zero(), one);
        while valid(q + d * hi) {
            lo = hi;
            hi += hi;
        }
        while hi - lo > one {
            let mid = lo.midpoint(hi);
            if valid(q + d * mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    };
    let mut hull = vec![p];
    while p.re < right {
        let up = Complex::new(T::zero(), one);
        let east = Complex::new(one, T::zero());
        let (mut a, mut b) = if valid(p + east) {
            (east, -up)
        } else {
            (up, east)
        };
        // The two directions form a unimodular basis bracketing the next slope.
        loop {
            if valid(p + a + b) {
                a += b * run(p + a, b);
            } else {
                let Some(mut hi) = candidate(p + b, a) else {
                    break;
                };
                let mut lo = T::zero();
                while hi - lo > one {
                    let mid = lo.midpoint(hi);
                    if inside(p + b + a * mid) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                if (p + b + a * hi).re > right {
                    break;
                }
                b += a * lo;
            }
        }
        p += a * run(p, a);
        hull.push(p);
    }
    hull
}

/// Returns a minimum-slope sum of two lower chains in increasing x order.
/// Every pairwise sum must have positive x.
pub fn minimum_slope_sum<T>(a: &[Complex<T>], b: &[Complex<T>]) -> Option<Complex<T>>
where
    T: Copy + Zero + PartialOrd + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let (i, j) = slope_pair(a.len(), |i| a[i], b.len(), |j| b[j], false);
    Some(a[i] + b[j])
}

// Locate the lower Minkowski edge crossing x=0 in the merged slope order.
fn separating_normal<T>(
    n: usize,
    a: impl Fn(usize) -> Complex<T>,
    m: usize,
    b: impl Fn(usize) -> Complex<T>,
) -> Option<Complex<T>>
where
    T: Signed,
{
    let (mut l, mut r, mut s, mut t) = (0, n, 0, m);
    while l < r || s < t {
        let i = l.midpoint(r) + (r - l) % 2;
        let j = s.midpoint(t) + (t - s) % 2;
        let before = (a(i) + b(j)).re < T::zero();
        let first = if l == r {
            false
        } else if s == t {
            true
        } else {
            let cross = (a(i) - a(i - 1)).cross(b(j) - b(j - 1));
            if before {
                cross >= T::zero()
            } else {
                cross < T::zero()
            }
        };
        match (before, first) {
            (true, true) => l = i,
            (true, false) => s = j,
            (false, true) => r = i - 1,
            (false, false) => t = j - 1,
        }
    }
    let u = (l < n).then(|| a(l + 1) - a(l));
    let v = (s < m).then(|| b(s + 1) - b(s));
    let edge = match (u, v) {
        (Some(x), Some(y)) => {
            if x.cross(y) >= T::zero() {
                x
            } else {
                y
            }
        }
        (Some(x), None) | (None, Some(x)) => x,
        _ => return None,
    };
    (edge.cross(a(l) + b(s)) > T::zero()).then(|| edge.rotate90())
}

fn slope_pair<T>(
    n: usize,
    a: impl Fn(usize) -> Complex<T>,
    m: usize,
    b: impl Fn(usize) -> Complex<T>,
    upper: bool,
) -> (usize, usize)
where
    T: Copy + Zero + PartialOrd + Add<Output = T> + Sub<Output = T> + Mul<Output = T>,
{
    let positive = |v: T| if upper { v < T::zero() } else { v > T::zero() };
    let (mut l, mut r, mut s, mut t) = (0, n, 0, m);
    while r - l > 1 || t - s > 1 {
        let i = l.midpoint(r);
        let j = s.midpoint(t);
        let p = a(i) + b(j);
        let u = (i > l).then(|| a(i) - a(i - 1));
        let v = (j > s).then(|| b(j) - b(j - 1));
        match (u, v) {
            (Some(u), Some(v)) if positive(u.cross(v)) => {
                if positive(v.cross(p)) {
                    l = i;
                } else {
                    t = j;
                }
            }
            (Some(u), Some(_)) => {
                if positive(u.cross(p)) {
                    s = j;
                } else {
                    r = i;
                }
            }
            (Some(u), None) => {
                if positive(u.cross(p)) {
                    l = i;
                } else {
                    r = i;
                }
            }
            (None, Some(v)) => {
                if positive(v.cross(p)) {
                    s = j;
                } else {
                    t = j;
                }
            }
            _ => unreachable!(),
        }
    }
    (l, s)
}

fn build_hull<T, const BOUNDARY: bool>(mut ps: Vec<Complex<T>>) -> Vec<Complex<T>>
where
    T: Copy + PartialOrd + Zero + Sub<Output = T> + Mul<Output = T>,
{
    ps.sort_unstable_by_key(|&p| TotalOrd(p));
    ps.dedup();
    if ps.len() <= 2 {
        ps
    } else {
        sorted_hull::<_, BOUNDARY>(ps.iter().copied())
    }
}

fn sorted_hull<T, const BOUNDARY: bool>(
    points: impl DoubleEndedIterator<Item = Complex<T>> + ExactSizeIterator + Clone,
) -> Vec<Complex<T>>
where
    T: Copy + PartialOrd + Zero + Sub<Output = T> + Mul<Output = T>,
{
    let len = points.len();
    if len <= 2 {
        return points.collect();
    }
    let mut hull: Vec<Complex<T>> = Vec::with_capacity(len + 1);
    for (upper, mut iter) in [(false, points.clone()), (true, points)] {
        let start = hull.len();
        while let Some(p) = if upper { iter.next_back() } else { iter.next() } {
            while hull.len() >= start + 2 {
                let n = hull.len();
                let a = hull[n - 2];
                let b = hull[n - 1];
                let turn = (b - a).cross(p - a);
                if turn > T::zero() || BOUNDARY && turn == T::zero() {
                    break;
                }
                hull.pop();
            }
            hull.push(p);
        }
        if BOUNDARY
            && !upper
            && hull.len() == len
            && hull[1..]
                .iter()
                .all(|&p| (hull[len - 1] - hull[0]).cross(p - hull[0]) == T::zero())
        {
            return hull;
        }
        hull.pop();
    }
    hull
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Approx, Ccw, furthest_pair};
    use std::collections::BTreeSet;

    type P = Complex<i128>;

    fn strict_hull(ps: Vec<P>) -> Vec<P> {
        let ps: Vec<_> = ps
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if ps.len() < 2 {
            return ps;
        }
        let first = ps[0];
        let mut result = vec![first];
        let mut current = first;
        loop {
            let mut next = *ps.iter().find(|&&p| p != current).unwrap();
            for &p in &ps {
                let cross = (next - current).cross(p - current);
                if cross < 0 || cross == 0 && (p - current).norm() > (next - current).norm() {
                    next = p;
                }
            }
            if next == first {
                break;
            }
            result.push(next);
            current = next;
        }
        result
    }

    #[test]
    fn test_convex_hull() {
        let points: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x, y)))
            .collect();
        for mask in 0..1usize << points.len() {
            let ps: Vec<_> = points
                .iter()
                .enumerate()
                .filter(|&(i, _)| mask >> i & 1 != 0)
                .map(|(_, &p)| p)
                .collect();
            let expected = strict_hull(ps.clone());
            let repeated: Vec<_> = ps.iter().flat_map(|&p| [p, p]).collect();
            let diameter = ps
                .iter()
                .flat_map(|&a| ps.iter().map(move |&b| (a - b).norm()))
                .max();
            let wide: Vec<_> = repeated.iter().map(|p| p.map(|v| v << 60)).collect();
            assert_eq!(
                furthest_pair(&wide).map(|(i, j)| {
                    assert_ne!(i, j);
                    (repeated[i] - repeated[j]).norm()
                }),
                diameter
            );
            let mut reversed = repeated.clone();
            reversed.reverse();
            for input in [ps.clone(), repeated, reversed] {
                let hull = ConvexHull::from_points(input.clone());
                assert_eq!(hull.as_slice(), expected);
                assert_eq!(hull.squared_diameter(), diameter);
                assert_eq!(hull.into_vec(), expected);
                let hull =
                    ConvexHull::from_points(input.iter().map(|p| p.map(|x| x as f64)).collect());
                assert_eq!(
                    hull.squared_diameter().map(Approx),
                    diameter.map(|x| Approx(x as f64))
                );
                for (x, y) in [
                    (1.0, 1.0),
                    (1e-10, 1.0),
                    (1.0, 9e-9),
                    (1e8, 1.0),
                    (1000.0, 1e-13),
                ] {
                    let mut points: Vec<_> = input
                        .iter()
                        .map(|p| Complex::new(p.re as f64 * x, p.im as f64 * y))
                        .collect();
                    if let Some(&p) = points.first() {
                        points.push(p + Complex::new(1e-10, 0.0));
                    }
                    let diameter = points
                        .iter()
                        .flat_map(|&a| points.iter().map(move |&b| (a - b).norm()))
                        .max_by_key(|&x| TotalOrd(x));
                    let hull = ConvexHull::from_points(points);
                    assert_eq!(hull.squared_diameter().map(Approx), diameter.map(Approx));
                    let vertices = hull.as_slice();
                    for i in 0..vertices.len() {
                        assert_ne!(
                            Ccw::new(
                                vertices[i],
                                vertices[(i + 1) % vertices.len()],
                                vertices[(i + 2) % vertices.len()],
                            ),
                            Ccw::Clockwise,
                            "vertices={vertices:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_transform() {
        let points: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x, y)))
            .collect();
        for mask in 0..1usize << points.len() {
            let ps: Vec<_> = points
                .iter()
                .enumerate()
                .filter(|&(i, _)| mask >> i & 1 != 0)
                .map(|(_, &p)| p)
                .collect();
            for factor in -2..=2 {
                for &by in &points {
                    let expected = strict_hull(ps.iter().map(|&p| p * factor + by).collect());
                    let mut hull = ConvexHull::from_points(ps.clone());
                    hull.scale(factor);
                    hull.translate(by);
                    assert_eq!(hull.as_slice(), expected);
                    let mut hull =
                        ConvexHull::from_points(ps.iter().map(|p| p.map(|x| x as f64)).collect());
                    hull.scale(factor as f64);
                    hull.translate(by.map(|x| x as f64));
                    assert_eq!(
                        hull.into_vec(),
                        expected
                            .iter()
                            .map(|p| p.map(|x| x as f64))
                            .collect::<Vec<_>>()
                    );
                }
            }
        }
    }

    #[test]
    fn test_minkowski_sum() {
        let points: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x, y)))
            .collect();
        let sets: Vec<Vec<_>> = (0..1usize << points.len())
            .map(|mask| {
                points
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| mask >> i & 1 != 0)
                    .map(|(_, &p)| p)
                    .collect()
            })
            .collect();
        let (left_by, right_by) = (P::new(2, -3), P::new(-5, 1));
        for (p, q) in [(1, 1), (4, 9), (-6, 3), (0, 10)] {
            let left: Vec<_> = sets
                .iter()
                .map(|ps| {
                    let mut hull = ConvexHull::from_points(ps.clone());
                    hull.scale(p);
                    hull.translate(left_by);
                    hull
                })
                .collect();
            let right: Vec<_> = sets
                .iter()
                .map(|ps| {
                    let mut hull = ConvexHull::from_points(ps.clone());
                    hull.scale(q);
                    hull.translate(right_by);
                    hull
                })
                .collect();
            for (i, ps) in sets.iter().enumerate() {
                for (j, qs) in sets.iter().enumerate() {
                    let result = left[i].minkowski_sum(&right[j]).into_vec();
                    let expected = strict_hull(
                        ps.iter()
                            .flat_map(|&a| {
                                qs.iter().map(move |&b| a * p + left_by + b * q + right_by)
                            })
                            .collect(),
                    );
                    assert_eq!(result, expected, "p={p}, q={q}, ps={ps:?}, qs={qs:?}");
                }
            }
        }
    }

    #[test]
    fn test_convex_queries() {
        use crate::geometry::Polygon;
        let ps: Vec<_> = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| P::new(x * 2, y * 2)))
            .collect();
        for mask in 0..1 << ps.len() {
            let hull = ConvexHull::from_points(
                (0..ps.len())
                    .filter(|i| mask >> i & 1 != 0)
                    .map(|i| ps[i])
                    .collect(),
            );
            let v = hull.as_slice();
            for x in -3..=3 {
                for y in -3..=3 {
                    let p = P::new(x, y);
                    let pos = Polygon(v).locate(p);
                    assert_eq!(hull.locate(p), pos, "{p:?} {v:?}");
                    assert_eq!(
                        hull.min_dot_product_index(p).map(|i| v[i].dot(p)),
                        v.iter().map(|a| a.dot(p)).min()
                    );
                    assert_eq!(
                        hull.max_dot_product_index(p).map(|i| v[i].dot(p)),
                        v.iter().map(|a| a.dot(p)).max()
                    );
                    if v.len() == 2
                        && (v[0] - p).cross(v[1] - p) == 0
                        && pos == Containment::Outside
                    {
                        let i = usize::from((v[0] - p).norm() > (v[1] - p).norm());
                        assert_eq!(hull.visible_range(p), Some((i, i)));
                    } else if v.len() >= 2 && pos == Containment::Outside {
                        let (a, b) = hull.visible_range(p).unwrap();
                        for i in 0..v.len() {
                            let visible = (v[(i + 1) % v.len()] - v[i]).cross(p - v[i]) <= 0;
                            assert_eq!(
                                (i + v.len() - a) % v.len() < (b + v.len() - a) % v.len(),
                                visible,
                                "{p:?} {v:?} {a} {b}"
                            );
                        }
                    }
                    if p == P::zero() {
                        continue;
                    }
                    for offset in [-2, 0, 1] {
                        let o = P::new(offset, 1);
                        let values: Vec<_> = v.iter().map(|&q| p.cross(q - o)).collect();
                        let zeros = values.iter().filter(|&&x| x == 0).count();
                        let expected = if zeros > 1
                            && (values.iter().all(|&x| x >= 0) || values.iter().all(|&x| x <= 0))
                        {
                            None
                        } else if values.iter().any(|&x| x > 0) && values.iter().any(|&x| x < 0) {
                            Some(1 + usize::from(v.len() > 2))
                        } else {
                            Some(zeros)
                        };
                        assert_eq!(
                            hull.count_boundary_intersections(&Line::new(o, o + p)),
                            expected
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_common_tangents() {
        let mut rng = crate::tools::Xorshift::default();
        for trial in 0..12000 {
            let mut make = |offset: P| {
                ConvexHull::from_points(
                    (0..12)
                        .map(|_| P::new(rng.rand(11) as i128, rng.rand(11) as i128) + offset)
                        .collect(),
                )
            };
            let a = make(P::new(0, 0));
            let b = make(P::new((trial % 31) - 15, (trial / 31 % 31) - 15));
            let (p, q) = (a.as_slice(), b.as_slice());
            if p.len() < 3 || q.len() < 3 {
                continue;
            }
            let side = |i: usize, j: usize, ps: &[P]| {
                let u = q[j] - p[i];
                let mut sign = 0;
                for &v in ps {
                    let d = u.cross(v - p[i]).signum();
                    if d != 0 {
                        if sign == -d {
                            return 0;
                        }
                        sign = d;
                    }
                }
                sign
            };
            let disjoint = p.iter().enumerate().any(|(i, &v)| {
                q.iter()
                    .all(|&u| (p[(i + 1) % p.len()] - v).cross(u - v) < 0)
            }) || q.iter().enumerate().any(|(i, &v)| {
                p.iter()
                    .all(|&u| (q[(i + 1) % q.len()] - v).cross(u - v) < 0)
            });
            let tangents = a.common_tangents(&b);
            assert_eq!(tangents.is_some(), disjoint, "{p:?} {q:?}");
            if let Some(t) = tangents {
                let mut signs = t.map(|(i, j)| (side(i, j, p), side(i, j, q)));
                signs.sort_unstable();
                assert_eq!(
                    signs,
                    [(-1, -1), (-1, 1), (1, -1), (1, 1)],
                    "{p:?} {q:?} {t:?}"
                );
            }
        }
    }

    #[test]
    fn test_max_area_triangle() {
        let mut rng = crate::tools::Xorshift::default();
        for n in 0..=60 {
            for trial in 0..32 {
                let h = ConvexHull::from_points(
                    (0..n)
                        .map(|i| {
                            let x = i as i128 - n as i128 / 2;
                            if trial == 0 {
                                P::new(x, x * x)
                            } else {
                                P::new(rng.rand(101) as i128, rng.rand(101) as i128)
                            }
                        })
                        .collect(),
                );
                let ps = h.as_slice();
                let area = |[a, b, c]: [usize; 3]| (ps[b] - ps[a]).cross(ps[c] - ps[a]);
                let expected = (0..ps.len())
                    .flat_map(|c| (0..c).flat_map(move |b| (0..b).map(move |a| area([a, b, c]))))
                    .max();
                assert_eq!(h.max_area_triangle().map(area), expected);
            }
        }
    }

    #[test]
    fn test_minimum_slope() {
        use crate::tools::Xorshift;
        let mut rng = Xorshift::default();
        for n in 1..=32 {
            for m in 1..=32 {
                let mut chain = |n| {
                    let mut y = rng.rand(100) as i128 - 50;
                    let mut slope = -20;
                    (1..=n)
                        .map(|x| {
                            slope += rng.rand(6) as i128;
                            y += slope;
                            P::new(x, y)
                        })
                        .collect::<Vec<_>>()
                };
                let (a, b) = (chain(n), chain(m));
                let result = minimum_slope_sum(&a, &b).unwrap();
                assert!(a.iter().any(|&x| b.contains(&(result - x))));
                assert!(
                    a.iter()
                        .all(|&x| b.iter().all(|&y| result.cross(x + y) >= 0))
                );
            }
        }
    }

    #[test]
    fn test_distance() {
        use crate::geometry::Polygon;
        use crate::tools::Xorshift;
        let mut rng = Xorshift::default();
        for n in 1..=20 {
            for m in 1..=20 {
                for gap in [0.0, 8.0, 15.0] {
                    let mut make = |n, dx| {
                        ConvexHull::from_points(
                            (0..n)
                                .map(|_| {
                                    Complex::new(rng.rand(10) as f64 + dx, rng.rand(10) as f64)
                                })
                                .collect(),
                        )
                    };
                    let a = make(n, 0.0);
                    let b = make(m, gap);
                    let mut expected = f64::INFINITY;
                    for (p, q) in [(&a.ps, &b.ps), (&b.ps, &a.ps)] {
                        for i in 0..p.len() {
                            if Polygon(q).locate(p[i]) != Containment::Outside {
                                expected = 0.0;
                            }
                            for j in 0..q.len() {
                                expected = expected.min(
                                    LineSegment::new(p[i], p[(i + 1) % p.len()])
                                        .distance(&LineSegment::new(q[j], q[(j + 1) % q.len()])),
                                );
                            }
                        }
                    }
                    assert_eq!(
                        a.distance(&b).map(Approx),
                        Some(Approx(expected)),
                        "{a:?} {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_integer_slopes() {
        use crate::tools::Xorshift;
        let mut rng = Xorshift::default();
        for n in 0..=30 {
            for _ in 0..50 {
                let ps: Vec<_> = (0..n)
                    .map(|_| P::new(rng.rand(18) as i128 - 9, rng.rand(25) as i128 - 12))
                    .collect();
                let hull = lower_integer_hull(ps.clone());
                assert_eq!(hull.first(), ps.iter().min());
                assert_eq!(hull.last().map(|p| p.re), ps.iter().map(|p| p.re).max());
                for (&a, &b) in hull.iter().zip(hull.iter().skip(1)) {
                    let d = b - a;
                    assert!(d.re > 0 && d.im % d.re == 0);
                    for x in a.re..=b.re {
                        let expected = (-24..=24)
                            .map(|s| ps.iter().map(|p| p.im + s * (x - p.re)).min().unwrap())
                            .max()
                            .unwrap();
                        assert_eq!(a.im + d.im / d.re * (x - a.re), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn test_rectangle_areas() {
        use crate::tools::Xorshift;
        let mut rng = Xorshift::default();
        for n in 1..=35 {
            let ps: Vec<_> = (0..n)
                .map(|_| Complex::new(rng.rand(20) as f64, rng.rand(20) as f64))
                .collect();
            let hull = ConvexHull::from_points(ps.clone());
            let (min, max) = hull.enclosing_rectangle_areas().unwrap();
            let width = |d: Complex<f64>| {
                let f = |p: &Complex<f64>| p.dot(d);
                ps.iter().map(f).reduce(f64::max).unwrap()
                    - ps.iter().map(f).reduce(f64::min).unwrap()
            };
            let area = |d: Complex<f64>| width(d) * width(d.rotate90());
            let mut largest = 0.0f64;
            for i in 0..4096 {
                let a = area(Complex::polar(
                    1.0,
                    i as f64 * std::f64::consts::FRAC_PI_2 / 4096.0,
                ));
                assert!(min <= a + 1e-8 && a <= max + 1e-8);
                largest = largest.max(a);
            }
            assert!(max - largest < 0.0001, "{max} {largest}");
            let mut smallest = f64::INFINITY;
            for &p in &ps {
                for &q in &ps {
                    if p != q {
                        smallest = smallest.min(area((p - q).unit()));
                    }
                }
            }
            if smallest.is_finite() {
                assert!((min - smallest).abs() < 1e-7);
            }
        }
    }

    #[test]
    fn test_lattice_hull() {
        for m in 1..=20i128 {
            for b in -8..=8 {
                let y = |x: i128| -(-(x * x + b * x)).div_euclid(m);
                let inside = |p: P| p.im >= y(p.re);
                let ans = lower_lattice_hull(P::new(-8, y(-8)), 12, inside, |q, d| {
                    if d.re == 0 {
                        return Some(y(q.re) - q.im);
                    }
                    (1..=20)
                        .rev()
                        .find(|&k| (q + d * k).re <= 12 && inside(q + d * k))
                });
                let ps: Vec<_> = (-8..=12).map(|x| P::new(x, y(x))).collect();
                let exp: Vec<_> = ps
                    .iter()
                    .copied()
                    .filter(|&a| {
                        ps.iter().all(|&p| {
                            p.re >= a.re
                                || ps.iter().all(|&q| q.re <= a.re || (a - p).cross(q - a) > 0)
                        })
                    })
                    .collect();
                assert_eq!(ans, exp);
            }
        }
    }
}
