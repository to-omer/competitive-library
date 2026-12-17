use super::{BinaryRepr, Complex, One, RadixSortKey, Signed, SliceSortExt, Unsigned, Xorshift};

/// Randomized strip sweep.
pub fn closest_pair_integer<T>(ps: &[Complex<T>]) -> Option<(usize, usize)>
where
    T: Signed + BinaryRepr,
    T::Unsigned: BinaryRepr + RadixSortKey,
{
    let n = ps.len();
    if n < 2 {
        return None;
    }
    let distance = |i: usize, j: usize| {
        let dx = ps[i].re - ps[j].re;
        let dy = ps[i].im - ps[j].im;
        dx * dx + dy * dy
    };
    if n <= 20 {
        let mut best = (T::maximum(), 0, 1);
        for i in 1..n {
            for j in 0..i {
                let d = distance(i, j);
                if d < best.0 {
                    best = (d, i, j);
                }
            }
        }
        return Some((best.1, best.2));
    }
    let mut rng = Xorshift::new();
    let mut best = T::maximum();
    let mut pair = (0, 1);
    for block in 0..n / 8 {
        let r = rng.rand64();
        let i = block * 8 + (r as usize & 7);
        let j = ((r as u128 * (n - 1) as u128) >> 64) as usize;
        let j = j + usize::from(j >= i);
        let d = distance(i, j);
        if d < best {
            best = d;
            pair = (i, j);
        }
        if best == T::zero() {
            return Some(pair);
        }
    }
    let x0 = ps.iter().map(|p| p.re).min().unwrap();
    let y0 = ps.iter().map(|p| p.im).min().unwrap();
    // Each difference fits half a word since its square fits a word.
    let width = T::zero().leading_zeros();
    let half = width / 2;
    let mask = (T::Unsigned::one() << half) - T::Unsigned::one();
    let pack = |p: &Complex<T>| ((p.im - y0).unsigned() << half) | (p.re - x0).unsigned();
    let x_of = move |p: T::Unsigned| (p & mask).signed();
    let y_of = move |p: T::Unsigned| (p >> half).signed();
    let mut a: Vec<_> = ps.iter().map(pack).collect();
    let mut limit = (best - T::one()).isqrt();
    let shift = width - limit.leading_zeros();
    let strip = move |p: T::Unsigned| (p >> half) >> shift;
    let bits = width - a.iter().map(|&p| p & mask).max().unwrap().leading_zeros();
    a.radix_sort_by_key(move |&p| (strip(p) << bits) | (p & mask));
    let mut answer = (pack(&ps[pair.0]), pack(&ps[pair.1]));
    let (mut start, mut end) = (0, 0);
    for (i, &p) in a.iter().enumerate() {
        if best == T::zero() {
            break;
        }
        let (x, y) = (x_of(p), y_of(p));
        if i != 0 && strip(p) != strip(a[i - 1]) {
            start = if strip(p) == strip(a[i - 1]) + T::Unsigned::one() {
                end
            } else {
                i
            };
            end = i;
        }
        let near = (y & ((T::one() << shift) - T::one())) < limit;
        while near && start < end && x_of(a[start]) + limit < x {
            start += 1;
        }
        // The strip width exceeds every coordinate gap that can improve the sample.
        let current = a[end..i]
            .iter()
            .rev()
            .take_while(|&&q| x - x_of(q) <= limit);
        let prev = a[start..end]
            .iter()
            .take_while(|&&q| near && x_of(q) <= x + limit);
        for &q in current.chain(prev) {
            let (dx, dy) = (x - x_of(q), y - y_of(q));
            let d = dx * dx + dy * dy;
            if d < best {
                best = d;
                answer = (p, q);
                if d == T::zero() {
                    break;
                }
            }
        }
        if best > T::zero() && limit * limit >= best {
            limit = (best - T::one()).isqrt();
        }
    }
    let i = ps.iter().position(|p| pack(p) == answer.0).unwrap();
    let j = ps.iter().rposition(|p| pack(p) == answer.1).unwrap();
    Some((i, j))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_and_duplicates() {
        for ps in crate::tools::testutil::point_sets() {
            let distance =
                |i: usize, j: usize| (ps[i].map(i128::from) - ps[j].map(i128::from)).norm();
            let expected = (0..ps.len())
                .flat_map(|i| (0..i).map(move |j| distance(i, j)))
                .min();
            let result = closest_pair_integer(&ps).map(|(i, j)| {
                assert_ne!(i, j);
                distance(i, j)
            });
            assert_eq!(result, expected);
        }
    }
}
