use super::{
    AddMulOperation, Associative, BarrettReduction, DotProduct, ExpBits, Group, Invertible, Magma,
    Monoid, One, Ring, SemiRing, Unital, Unsigned, Wrapping, array,
};
use std::{marker::PhantomData, mem::swap, ops::Range};

fn choose2(n: Wrapping<u64>) -> Wrapping<u64> {
    // Halve the even factor before multiplying modulo 2^64.
    n / 2 * (n - 1 + (n.0 & 1))
}

/// Sum of Floor of Linear mod 2^64
///
/// $$\sum_{i=0}^{n-1}\left\lfloor\frac{a\times i+b}{m}\right\rfloor$$
pub fn floor_sum(n: u64, a: u64, b: u64, m: u64) -> u64 {
    let mut ans = Wrapping(0u64);
    let (mut n, mut m, mut a, mut b) = (Wrapping(n), m, a, b);
    loop {
        let br = BarrettReduction::<u64>::new(m);
        if a >= m {
            let (q, r) = br.div_rem(a);
            ans += choose2(n) * q;
            a = r;
        }
        let (q, r) = br.div_rem(b);
        ans += n * q;
        b = r;
        let (q, r) = if let Some(y_max) = n.0.checked_mul(a).and_then(|x| x.checked_add(b)) {
            if y_max < m {
                break;
            }
            br.div_rem(y_max)
        } else {
            let y_max = n.0 as u128 * a as u128 + b as u128;
            ((y_max / m as u128) as u64, (y_max % m as u128) as u64)
        };
        n = Wrapping(q);
        b = r;
        swap(&mut m, &mut a);
    }
    ans.0
}

/// Sum of Floor of Linear mod 2^64
///
/// $$\sum_{i=l}^{r-1}\left\lfloor\frac{a\times i+b}{m}\right\rfloor$$
pub fn floor_sum_i64(l: i64, r: i64, a: i64, b: i64, m: u64) -> i64 {
    let mut ans = Wrapping(0i64);
    let (n, m, a, b) = (
        Wrapping((r - l) as u64),
        m as i64,
        a,
        (Wrapping(l) * a + b).0,
    );
    let a = if a < 0 {
        let r = a.rem_euclid(m);
        let nc2 = choose2(n);
        ans -= Wrapping(nc2.0 as _) * ((Wrapping(r) - a) / m);
        r
    } else {
        a
    };
    let b = if b < 0 {
        let r = b.rem_euclid(m);
        ans -= Wrapping(n.0 as _) * ((Wrapping(r) - b) / m);
        r
    } else {
        b
    };
    (ans + floor_sum(n.0, a as u64, b as u64, m as u64) as i64).0
}

pub fn floor_sum_range_freq(l: i64, r: i64, a: i64, b: i64, m: u64, range: Range<i64>) -> i64 {
    if range.start >= range.end {
        return 0;
    }
    assert!(0 <= range.start && range.end <= m as i64);
    let x1 = floor_sum_i64(l, r, a, b - range.start, m);
    let x2 = floor_sum_i64(l, r, a, b - range.end, m);
    x1 - x2
}

struct FloorSum<R, const X: usize, const Y: usize>
where
    R: SemiRing,
{
    _marker: PhantomData<fn() -> R>,
}

#[derive(Debug)]
struct FloorSumData<R, const X: usize, const Y: usize>
where
    R: SemiRing,
{
    dp: [[R::T; Y]; X],
    dx: R::T,
    dy: R::T,
    _marker: PhantomData<fn() -> R>,
}

impl<R, const X: usize, const Y: usize> Clone for FloorSumData<R, X, Y>
where
    R: SemiRing,
{
    fn clone(&self) -> Self {
        Self {
            dp: self.dp.clone(),
            dx: self.dx.clone(),
            dy: self.dy.clone(),
            _marker: self._marker,
        }
    }
}

impl<R, const X: usize, const Y: usize> FloorSum<R, X, Y>
where
    R: SemiRing,
{
    fn to_x() -> FloorSumData<R, X, Y> {
        let mut dp = array![array![R::zero(); Y]; X];
        dp[0][0] = R::one();
        FloorSumData {
            dp,
            dx: R::one(),
            dy: R::zero(),
            _marker: PhantomData,
        }
    }
    fn to_y() -> FloorSumData<R, X, Y> {
        FloorSumData {
            dp: array![array![R::zero(); Y]; X],
            dx: R::zero(),
            dy: R::one(),
            _marker: PhantomData,
        }
    }
}

impl<R, const X: usize, const Y: usize> FloorSum<R, X, Y>
where
    R: Ring<Additive: Invertible>,
{
    fn offset(x: i64, y: i64) -> FloorSumData<R, X, Y> {
        FloorSumData {
            dp: array![array![R::zero(); Y]; X],
            dx: R::Additive::signed_pow(R::one(), x),
            dy: R::Additive::signed_pow(R::one(), y),
            _marker: PhantomData,
        }
    }
}

impl<R, const X: usize, const Y: usize> FloorSum<R, X, Y>
where
    R: SemiRing,
{
    fn append(
        a: &FloorSumData<R, X, Y>,
        b: &FloorSumData<R, X, Y>,
        weight: Option<&R::T>,
    ) -> FloorSumData<R, X, Y> {
        let mut dp = b.dp.clone();
        if let Some(p) = weight {
            for row in &mut dp {
                for x in row {
                    R::mul_assign(x, p);
                }
            }
        }
        // Pascal's recurrence applies the binomial shifts by dy and dx in place.
        for row in &mut dp {
            for start in 1..Y {
                for j in (start..Y).rev() {
                    let term = R::mul(&row[j - 1], &a.dy);
                    R::add_assign(&mut row[j], &term);
                }
            }
        }
        for start in 1..X {
            for i in (start..X).rev() {
                let (lo, hi) = dp.split_at_mut(i);
                for (x, y) in hi[0].iter_mut().zip(&lo[i - 1]) {
                    R::add_assign(x, &R::mul(y, &a.dx));
                }
            }
        }
        for (row, other) in dp.iter_mut().zip(&a.dp) {
            for (x, y) in row.iter_mut().zip(other) {
                R::add_assign(x, y);
            }
        }
        FloorSumData {
            dp,
            dx: R::add(&a.dx, &b.dx),
            dy: R::add(&a.dy, &b.dy),
            _marker: PhantomData,
        }
    }
}

impl<R, const X: usize, const Y: usize> Magma for FloorSum<R, X, Y>
where
    R: SemiRing,
{
    type T = FloorSumData<R, X, Y>;

    fn operate(a: &Self::T, b: &Self::T) -> Self::T {
        Self::append(a, b, None)
    }
}

impl<R, const X: usize, const Y: usize> Unital for FloorSum<R, X, Y>
where
    R: SemiRing,
{
    fn unit() -> Self::T {
        FloorSumData {
            dp: array![array![R::zero(); Y]; X],
            dx: R::zero(),
            dy: R::zero(),
            _marker: PhantomData,
        }
    }
}

impl<R, const X: usize, const Y: usize> Associative for FloorSum<R, X, Y> where R: SemiRing {}

/// Path of n horizontal x steps. At column i the height is floor((a*i+b)/m),
/// reached by y steps before the next x (also at i=n). Requires m>0 and a*n+b to fit in U.
pub fn floor_monoid_product<M, U>(
    mut x: M::T,
    mut y: M::T,
    mut n: U,
    mut a: U,
    mut b: U,
    mut m: U,
) -> M::T
where
    M: Monoid,
    U: Unsigned + ExpBits,
{
    let mut c = (a * n + b) / m;
    let mut pre = M::unit();
    let mut suf = M::unit();
    loop {
        let (p, q) = (a / m, b / m);
        a %= m;
        b %= m;
        let append = |z: &mut M::T, k: U| {
            if k == U::one() {
                *z = M::operate(z, &y);
            } else if k != U::zero() {
                *z = M::operate(z, &M::pow(y.clone(), k));
            }
        };
        append(&mut x, p);
        append(&mut pre, q);
        c -= p * n + q;
        if c == U::zero() {
            break;
        }
        let d = (m * c - b - U::one()) / a + U::one();
        if n - d == U::one() {
            suf = M::operate(&x, &suf);
        } else if n != d {
            suf = M::operate(&M::pow(x.clone(), n - d), &suf);
        }
        suf = M::operate(&y, &suf);
        // Take the first x step here instead of adding a to the next intercept.
        pre = M::operate(&pre, &x);
        b = m - b - U::one();
        n = c - U::one();
        c = d - U::one();
        swap(&mut m, &mut a);
        swap(&mut x, &mut y);
    }
    x = M::pow(x.clone(), n);
    M::operate(&M::operate(&pre, &x), &suf)
}

/// $$\sum_{i=0}^{n-1}i^X\left\lfloor\frac{a\times i+b}{m}\right\rfloor^Y$$
/// Requires m>0 and a*n+b to fit in u64.
pub fn floor_sum_polynomial<T, const X: usize, const Y: usize>(
    n: u64,
    a: u64,
    b: u64,
    m: u64,
) -> [[T; Y]; X]
where
    T: DotProduct + One,
{
    debug_assert!(a == 0 || n <= (u64::MAX - b) / a);
    floor_monoid_product::<FloorSum<AddMulOperation<T>, X, Y>, _>(
        FloorSum::<AddMulOperation<T>, X, Y>::to_x(),
        FloorSum::<AddMulOperation<T>, X, Y>::to_y(),
        n,
        a,
        b,
        m,
    )
    .dp
}

/// $$\sum_{i=l}^{r-1}i^X\left\lfloor\frac{a\times i+b}{m}\right\rfloor^Y$$
pub fn floor_sum_polynomial_i64<T, const X: usize, const Y: usize>(
    l: i64,
    r: i64,
    a: i64,
    b: i64,
    m: u64,
) -> [[T; Y]; X]
where
    T: DotProduct + One,
    AddMulOperation<T>: SemiRing<T = T, Additive: Invertible>,
{
    assert!(l <= r);
    assert!(m > 0);

    if a < 0 {
        let mut ans = floor_sum_polynomial_i64::<T, X, Y>(-r + 1, -l + 1, -a, b, m);
        for ans in ans.iter_mut().skip(1).step_by(2) {
            for ans in ans.iter_mut() {
                *ans = AddMulOperation::<T>::neg(ans);
            }
        }
        return ans;
    }

    let add_x = l;
    let n = (r - l) as u64;
    let b = a * add_x + b;

    let add_y = b.div_euclid(m as i64);
    let b = b.rem_euclid(m as i64);
    assert!(a >= 0);
    assert!(b >= 0);
    let data = floor_monoid_product::<FloorSum<AddMulOperation<T>, X, Y>, _>(
        FloorSum::<AddMulOperation<T>, X, Y>::to_x(),
        FloorSum::<AddMulOperation<T>, X, Y>::to_y(),
        n,
        a as u64,
        b as u64,
        m,
    );

    let offset = FloorSum::<AddMulOperation<T>, X, Y>::offset(add_x, add_y);
    FloorSum::<AddMulOperation<T>, X, Y>::operate(&offset, &data).dp
}

/// $$\sum_{i=0}^{n-1}p^iq^{\left\lfloor\frac{a\times i+b}{m}\right\rfloor}(i+u)^X\left(\left\lfloor\frac{a\times i+b}{m}\right\rfloor+v\right)^Y$$
/// Requires commutative multiplication, m>0 and a*n+b to fit in U.
pub fn floor_sum_polynomial_weighted<T, const X: usize, const Y: usize, U>(
    n: U,
    a: U,
    b: U,
    m: U,
    [u, v]: [T; 2],
    [p, q]: [T; 2],
) -> [[T; Y]; X]
where
    T: DotProduct + One,
    U: Unsigned + ExpBits,
{
    if X == 1 && Y == 1 {
        let sum = FloorPowerSum::<AddMulOperation<T>>::sum(p, q, n, a, b, m);
        return array![array![sum.clone(); Y]; X];
    }
    let mut x = FloorSum::<AddMulOperation<T>, X, Y>::to_x();
    for j in 1..Y {
        x.dp[0][j] = x.dp[0][j - 1].clone() * v.clone();
    }
    for i in 1..X {
        for j in 0..Y {
            x.dp[i][j] = x.dp[i - 1][j].clone() * u.clone();
        }
    }
    let y = FloorSum::<AddMulOperation<T>, X, Y>::to_y();
    floor_monoid_product::<WeightedFloorSum<AddMulOperation<T>, X, Y>, _>(
        (x, p),
        (y, q),
        n,
        a,
        b,
        m,
    )
    .0
    .dp
}

struct WeightedFloorSum<R, const X: usize, const Y: usize>(PhantomData<fn() -> R>);

impl<R, const X: usize, const Y: usize> Magma for WeightedFloorSum<R, X, Y>
where
    R: SemiRing,
{
    type T = (FloorSumData<R, X, Y>, R::T);

    fn operate((a, p): &Self::T, (b, q): &Self::T) -> Self::T {
        (FloorSum::append(a, b, Some(p)), R::mul(p, q))
    }
}

impl<R, const X: usize, const Y: usize> Associative for WeightedFloorSum<R, X, Y> where R: SemiRing {}

impl<R, const X: usize, const Y: usize> Unital for WeightedFloorSum<R, X, Y>
where
    R: SemiRing,
{
    fn unit() -> Self::T {
        (FloorSum::unit(), R::one())
    }
}

#[derive(Debug)]
struct FloorPowerSum<R>
where
    R: SemiRing,
{
    x: R::T,
    sum: R::T,
}

impl<R> Clone for FloorPowerSum<R>
where
    R: SemiRing,
{
    fn clone(&self) -> Self {
        Self {
            x: self.x.clone(),
            sum: self.sum.clone(),
        }
    }
}

impl<R> FloorPowerSum<R>
where
    R: SemiRing,
{
    fn to_x(x: R::T) -> Self {
        Self { x, sum: R::one() }
    }
    fn to_y(y: R::T) -> Self {
        Self {
            x: y,
            sum: R::zero(),
        }
    }

    fn sum<U>(x: R::T, y: R::T, n: U, a: U, b: U, m: U) -> R::T
    where
        U: Unsigned + ExpBits,
    {
        floor_monoid_product::<Self, _>(Self::to_x(x), Self::to_y(y), n, a, b, m).sum
    }
}

impl<R> Magma for FloorPowerSum<R>
where
    R: SemiRing,
{
    type T = Self;

    fn operate(a: &Self::T, b: &Self::T) -> Self::T {
        Self {
            x: R::mul(&a.x, &b.x),
            sum: R::add(&a.sum, &R::mul(&a.x, &b.sum)),
        }
    }
}

impl<R> Unital for FloorPowerSum<R>
where
    R: SemiRing,
{
    fn unit() -> Self::T {
        Self {
            x: R::one(),
            sum: R::zero(),
        }
    }
}

impl<R> Associative for FloorPowerSum<R> where R: SemiRing {}

/// $$\sum_{i=0}^{n-1}x^iy^{\left\lfloor\frac{a\times i+b}{m}\right\rfloor}$$
/// Requires m>0 and a*n+b to fit in u64.
pub fn floor_power_sum<R>(x: R::T, y: R::T, n: u64, a: u64, b: u64, m: u64) -> R::T
where
    R: SemiRing,
{
    FloorPowerSum::<R>::sum(x, y, n, a, b, m)
}

#[cfg(kani)]
mod verification {
    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn proof_floor_sum_u64_boundary() {
        let n: u64 = kani::any();
        let b: u64 = kani::any();
        let expected = if b == u64::MAX {
            n
        } else {
            n.saturating_sub(u64::MAX - b)
        };
        kani::assert(
            floor_sum(n, 1, b, u64::MAX) == expected,
            "For every u64 length n and intercept b, floor_sum(n, 1, b, u64::MAX) counts exactly the terms reaching the modulus, even when n + b exceeds u64::MAX",
        );
        kani::cover!(n == u64::MAX && b == u64::MAX - 1);
        kani::cover!(n == 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{num::mint_basic::MInt998244353, tools::Xorshift};

    #[test]
    fn test_floor_sum() {
        for m in crate::tools::testutil::integer_cases(1..=u64::MAX) {
            for n in 0..=16u64 {
                let a = m / n.max(1);
                let b = m - a * n;
                let values = (0..n).map(|i| u128::from(i) * u128::from(a) + u128::from(b));
                let expected: u128 = values.map(|v| v / u128::from(m)).sum();
                assert_eq!(u128::from(floor_sum(n, a, b, m)), expected);
            }
        }
        const A: u64 = 1_000;
        const B: i64 = 1_000;
        const Q: usize = 1_000;
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            let (n, a, b, m) = rng.random((..A, ..A, ..A, 1..A));
            let expected: u64 = (0..n).map(|i| (a * i + b) / m).sum();
            let result = floor_sum(n, a, b, m);
            assert_eq!(expected, result);

            let (mut l, mut r, a, b) = rng.random((-B..B, -B..B, -B..B, -B..B));
            if l > r {
                swap(&mut l, &mut r);
            }
            let expected: i64 = (l..r).map(|i| (a * i + b).div_euclid(m as i64)).sum();
            let result = floor_sum_i64(l, r, a, b, m);
            assert_eq!(expected, result);

            let (mut lv, mut rv) = rng.random((0..m as i64, 0..m as i64));
            if lv > rv {
                swap(&mut lv, &mut rv);
            }
            let range = lv..rv + 1;
            let expected = (l..r)
                .filter(|&i| range.contains(&(a * i + b).rem_euclid(m as i64)))
                .count() as i64;
            let result = floor_sum_range_freq(l, r, a, b, m, range);
            assert_eq!(expected, result);
        }
    }

    #[test]
    fn test_floor_sum_polynomial() {
        for m in crate::tools::testutil::integer_cases(1..=u64::MAX) {
            for n in 1..=16 {
                let (a, b) = (m / n, m % n);
                let sum: u128 = (0..n)
                    .map(|i| (u128::from(a) * u128::from(i) + u128::from(b)) / u128::from(m))
                    .sum();
                assert_eq!(
                    floor_sum_polynomial::<u64, 1, 2>(n, a, b, m),
                    [[n, sum as u64]]
                );
            }
        }
        const P: usize = 3;
        const A: u64 = 100;
        const B: i64 = 100;
        const Q: usize = 1_000;
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            let (n, a, b, m) = rng.random((..A, ..A, ..A, 1..A));
            let mut expected: [[u64; P]; P] = [[0; P]; P];
            for (x, expected) in expected.iter_mut().enumerate() {
                for (y, expected) in expected.iter_mut().enumerate() {
                    *expected = (0..n)
                        .map(|i| i.pow(x as u32) * ((a * i + b) / m).pow(y as u32))
                        .sum();
                }
            }
            let result = floor_sum_polynomial::<u64, P, P>(n, a, b, m);
            assert_eq!(expected, result);

            let [p, q, u, v] = [a % 7, b % 7, n % 11, m % 11].map(MInt998244353::from);
            let mut weighted = [[MInt998244353::from(0); P]; P];
            for i in 0..n {
                let j = (a * i + b) / m;
                let w = p.pow(i as usize) * q.pow(j as usize);
                for (x, row) in weighted.iter_mut().enumerate() {
                    for (y, t) in row.iter_mut().enumerate() {
                        *t += w
                            * (MInt998244353::from(i) + u).pow(x)
                            * (MInt998244353::from(j) + v).pow(y);
                    }
                }
            }
            assert_eq!(
                floor_sum_polynomial_weighted(n, a, b, m, [u, v], [p, q]),
                weighted
            );
            assert_eq!(
                floor_sum_polynomial_weighted(n, a, b, m, [u, v], [p, q]),
                [[weighted[0][0]]]
            );

            let (mut l, mut r, a, b) = rng.random((-B..B, -B..B, -B..B, -B..B));
            if l > r {
                swap(&mut l, &mut r);
            }
            let mut expected: [[i64; P]; P] = [[0; P]; P];
            for (x, expected) in expected.iter_mut().enumerate() {
                for (y, expected) in expected.iter_mut().enumerate() {
                    *expected = (l..r)
                        .map(|i| i.pow(x as u32) * (a * i + b).div_euclid(m as i64).pow(y as u32))
                        .sum();
                }
            }
            let result = floor_sum_polynomial_i64::<i64, P, P>(l, r, a, b, m);
            assert_eq!(expected, result);
        }
    }

    #[test]
    fn test_floor_power_sum() {
        for m in crate::tools::testutil::integer_cases(1..=u64::MAX) {
            for n in 1..=16 {
                let (a, b) = (m / n, m % n);
                let expected: u128 = (0..n)
                    .map(|i| {
                        let h = (u128::from(a) * u128::from(i) + u128::from(b)) / u128::from(m);
                        (1u128 << i) * 3u128.pow(h as u32)
                    })
                    .sum();
                assert_eq!(
                    u128::from(floor_power_sum::<AddMulOperation<u64>>(2, 3, n, a, b, m)),
                    expected
                );
            }
        }
        const A: u64 = 1_000;
        const Q: usize = 1_000;
        let mut rng = Xorshift::default();
        for _ in 0..Q {
            let (n, a, b, m) = rng.random((..A, ..A, ..A, 1..A));
            let x: MInt998244353 = rng.random(..);
            let y: MInt998244353 = rng.random(..);
            let expected: MInt998244353 = (0..n)
                .map(|i| {
                    let floor = (a * i + b) / m;
                    x.pow(i as _) * y.pow(floor as _)
                })
                .sum();
            let result = floor_power_sum::<AddMulOperation<MInt998244353>>(x, y, n, a, b, m);
            assert_eq!(expected, result);
        }
    }

    #[test]
    fn floor_path() {
        use crate::{algebra::ConcatenateOperation, tools::testutil::integer_cases};
        let cases: Vec<_> = integer_cases(0..=u8::MAX).collect();
        for &n in &cases {
            for a in 0..=u8::MAX {
                let Some(an) = a.checked_mul(n) else { break };
                for b in integer_cases(0..=u8::MAX - an) {
                    for &m in &cases[1..] {
                        let h = |i: u8| {
                            ((i128::from(a) * i128::from(i) + i128::from(b)) / i128::from(m))
                                as usize
                        };
                        let mut expected = Vec::with_capacity(n as usize + h(n));
                        for i in 0..=n {
                            expected.resize(i as usize + h(i), true);
                            if i < n {
                                expected.push(false);
                            }
                        }
                        assert_eq!(
                            floor_monoid_product::<ConcatenateOperation<bool>, _>(
                                vec![false],
                                vec![true],
                                n,
                                a,
                                b,
                                m
                            ),
                            expected,
                            "{n} {a} {b} {m}"
                        );
                    }
                }
            }
        }
    }
}
