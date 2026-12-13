use super::{
    BinaryRepr, Complex, ConvexHull, One, RadixSortKey, Signed, SliceSortExt, Unsigned, Zero,
};

/// Original indices maximizing squared distance.
pub fn furthest_pair<T>(ps: &[Complex<T>]) -> Option<(usize, usize)>
where
    T: Signed,
    T::Unsigned: BinaryRepr + RadixSortKey,
{
    if ps.len() < 2 {
        return None;
    }
    let x = ps.iter().map(|p| p.re).min()?;
    let y = ps.iter().map(|p| p.im).min()?;
    let half = T::Unsigned::zero().leading_zeros() / 2;
    let mask = (T::Unsigned::one() << half) - T::Unsigned::one();
    let mut keys: Vec<_> = ps
        .iter()
        .map(|p| ((p.re - x).unsigned() << half) | (p.im - y).unsigned())
        .collect();
    keys.radix_sort_by_key(|&k| k);
    keys.dedup();
    let (a, b) = ConvexHull::from_sorted_points(
        keys.iter()
            .map(|&k| Complex::new((k >> half).signed() + x, (k & mask).signed() + y)),
    )
    .diameter_pair()?;
    Some((
        ps.iter().position(|&p| p == a)?,
        ps.iter().rposition(|&p| p == b)?,
    ))
}
