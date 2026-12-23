use super::{
    Associative, Gf2_63, Magma, Mersenne61, Monoid, Ring, SemiRing, Unital, Xorshift,
    advise_huge_pages,
};
use std::{
    cmp::Ordering,
    fmt::{self, Debug},
    marker::PhantomData,
    ops::{Bound, Range, RangeBounds, RangeInclusive},
};

pub trait RollingHasher {
    type T;
    type Hash: Copy + Eq;
    fn init_with_rng(len: usize, rng: &mut Xorshift);
    fn init(len: usize) {
        let mut rng = Xorshift::new();
        Self::init_with_rng(len, &mut rng);
    }
    fn ensure(len: usize);
    fn hash_sequence<I>(iter: I) -> HashedSequence<Self>
    where
        I: IntoIterator<Item = Self::T>;
    fn hash_substr(hashed: &[Self::Hash]) -> Hashed<Self>;
    fn concat_hash(x: &Hashed<Self>, y: &Hashed<Self>) -> Hashed<Self>;
    fn empty_hash() -> Hashed<Self>;
    fn hash_element(x: Self::T) -> Hashed<Self>;
    fn hash_grid<I>(rows: I) -> HashedGrid<Self>
    where
        I: IntoIterator<Item: IntoIterator<Item = Self::T>>;
    fn hash_rect(
        grid: &HashedGrid<Self>,
        rows: Range<usize>,
        cols: Range<usize>,
    ) -> HashedRect<Self::Hash>;
}

#[derive(Debug)]
pub struct HashedSequence<Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    hashed: Vec<Hasher::Hash>,
    _marker: PhantomData<fn() -> Hasher>,
}

impl<Hasher> HashedSequence<Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn new(hashed: Vec<Hasher::Hash>) -> Self {
        Self {
            hashed,
            _marker: PhantomData,
        }
    }
    pub fn len(&self) -> usize {
        self.hashed.len() - 1
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn range<R>(&self, range: R) -> HashedRange<'_, Hasher>
    where
        R: RangeBounds<usize>,
    {
        HashedRange::new(&self.hashed[to_range(range, self.len())])
    }
    pub fn hash_range<R>(&self, range: R) -> Hashed<Hasher>
    where
        R: RangeBounds<usize>,
    {
        self.range(range).hash()
    }
}

#[derive(Debug)]
pub struct HashedRange<'a, Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    hashed: &'a [Hasher::Hash],
    _marker: PhantomData<fn() -> Hasher>,
}

impl<Hasher> Clone for HashedRange<'_, Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn clone(&self) -> Self {
        *self
    }
}

impl<Hasher> Copy for HashedRange<'_, Hasher> where Hasher: RollingHasher + ?Sized {}

impl<Hasher> PartialEq for HashedRange<'_, Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn eq(&self, other: &Self) -> bool {
        self.hash() == other.hash()
    }
}

impl<Hasher> Eq for HashedRange<'_, Hasher> where Hasher: RollingHasher + ?Sized {}

impl<Hasher> PartialOrd for HashedRange<'_, Hasher>
where
    Hasher: RollingHasher<Hash: PartialOrd> + ?Sized,
{
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        let n = self.longest_common_prefix(other);
        match (self.len() > n, other.len() > n) {
            (true, true) => {
                let x = self.hash_range(n..=n);
                let y = other.hash_range(n..=n);
                x.hash.partial_cmp(&y.hash)
            }
            (x, y) => Some(x.cmp(&y)),
        }
    }
}

impl<Hasher> Ord for HashedRange<'_, Hasher>
where
    Hasher: RollingHasher<Hash: Ord> + ?Sized,
{
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.longest_common_prefix(other);
        match (self.len() > n, other.len() > n) {
            (true, true) => {
                let x = self.hash_range(n..=n);
                let y = other.hash_range(n..=n);
                x.hash.cmp(&y.hash)
            }
            (x, y) => x.cmp(&y),
        }
    }
}

impl<'a, Hasher> HashedRange<'a, Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn new(hashed: &'a [Hasher::Hash]) -> Self {
        Self {
            hashed,
            _marker: PhantomData,
        }
    }
    pub fn len(&self) -> usize {
        self.hashed.len() - 1
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn range<R>(&self, range: R) -> HashedRange<'a, Hasher>
    where
        R: RangeBounds<usize>,
    {
        HashedRange::new(&self.hashed[to_range(range, self.len())])
    }
    pub fn hash_range<R>(&self, range: R) -> Hashed<Hasher>
    where
        R: RangeBounds<usize>,
    {
        self.range(range).hash()
    }
    pub fn hash(&self) -> Hashed<Hasher> {
        Hasher::hash_substr(self.hashed)
    }
    pub fn longest_common_prefix(&self, other: &Self) -> usize {
        let n = self.len().min(other.len());
        let mut ok = 0usize;
        let mut err = n + 1;
        while ok + 1 < err {
            let mid = ok.midpoint(err);
            if self.range(..mid).hash() == other.range(..mid).hash() {
                ok = mid;
            } else {
                err = mid;
            }
        }
        ok
    }
    pub fn chainable(self) -> HashedRangeChained<'a, Hasher> {
        vec![self].into()
    }
}

pub struct HashedRangeChained<'a, Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    chained: Vec<HashedRange<'a, Hasher>>,
    _marker: PhantomData<fn() -> Hasher>,
}

impl<Hasher: Debug> Debug for HashedRangeChained<'_, Hasher>
where
    Hasher: RollingHasher<Hash: Debug> + ?Sized,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HashedRangeChained")
            .field("chained", &self.chained)
            .finish()
    }
}

impl<Hasher: Default> Default for HashedRangeChained<'_, Hasher>
where
    Hasher: RollingHasher,
{
    fn default() -> Self {
        Self {
            chained: Default::default(),
            _marker: Default::default(),
        }
    }
}

impl<Hasher: Clone> Clone for HashedRangeChained<'_, Hasher>
where
    Hasher: RollingHasher,
{
    fn clone(&self) -> Self {
        Self {
            chained: self.chained.clone(),
            _marker: self._marker,
        }
    }
}

impl<Hasher> PartialEq for HashedRangeChained<'_, Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn eq(&self, other: &Self) -> bool {
        let mut a = self.chained.iter().cloned();
        let mut b = other.chained.iter().cloned();
        macro_rules! next {
            ($iter:expr) => {
                loop {
                    if let Some(x) = $iter.next() {
                        if x.len() > 0 {
                            break Some(x);
                        }
                    } else {
                        break None;
                    }
                }
            };
        }
        let mut x: Option<HashedRange<'_, Hasher>> = None;
        let mut y: Option<HashedRange<'_, Hasher>> = None;
        loop {
            if x.is_none_or(|x| x.is_empty()) {
                x = next!(a);
            }
            if y.is_none_or(|y| y.is_empty()) {
                y = next!(b);
            }
            if let (Some(x), Some(y)) = (&mut x, &mut y) {
                let k = x.len().min(y.len());
                if x.range(..k) != y.range(..k) {
                    return false;
                }
                *x = x.range(k..);
                *y = y.range(k..);
            } else {
                break x.is_none() == y.is_none();
            }
        }
    }
}

impl<Hasher> Eq for HashedRangeChained<'_, Hasher> where Hasher: RollingHasher + ?Sized {}

impl<Hasher> PartialOrd for HashedRangeChained<'_, Hasher>
where
    Hasher: RollingHasher<Hash: PartialOrd> + ?Sized,
{
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        let mut a = self.chained.iter().cloned();
        let mut b = other.chained.iter().cloned();
        macro_rules! next {
            ($iter:expr) => {
                loop {
                    if let Some(x) = $iter.next() {
                        if x.len() > 0 {
                            break Some(x);
                        }
                    } else {
                        break None;
                    }
                }
            };
        }
        let mut x: Option<HashedRange<'_, Hasher>> = None;
        let mut y: Option<HashedRange<'_, Hasher>> = None;
        loop {
            if x.is_none_or(|x| x.is_empty()) {
                x = next!(a);
            }
            if y.is_none_or(|y| y.is_empty()) {
                y = next!(b);
            }
            if let (Some(x), Some(y)) = (&mut x, &mut y) {
                let k = x.longest_common_prefix(y);
                if x.len() > k && y.len() > k {
                    let x = x.hash_range(k..=k);
                    let y = y.hash_range(k..=k);
                    break x.hash.partial_cmp(&y.hash);
                };
                *x = x.range(k..);
                *y = y.range(k..);
            } else {
                break x.is_some().partial_cmp(&y.is_some());
            }
        }
    }
}

impl<Hasher> Ord for HashedRangeChained<'_, Hasher>
where
    Hasher: RollingHasher<Hash: Ord> + ?Sized,
{
    fn cmp(&self, other: &Self) -> Ordering {
        let mut a = self.chained.iter().cloned();
        let mut b = other.chained.iter().cloned();
        macro_rules! next {
            ($iter:expr) => {
                loop {
                    if let Some(x) = $iter.next() {
                        if x.len() > 0 {
                            break Some(x);
                        }
                    } else {
                        break None;
                    }
                }
            };
        }
        let mut x: Option<HashedRange<'_, Hasher>> = None;
        let mut y: Option<HashedRange<'_, Hasher>> = None;
        loop {
            if x.is_none_or(|x| x.is_empty()) {
                x = next!(a);
            }
            if y.is_none_or(|y| y.is_empty()) {
                y = next!(b);
            }
            if let (Some(x), Some(y)) = (&mut x, &mut y) {
                let k = x.longest_common_prefix(y);
                if x.len() > k && y.len() > k {
                    let x = x.hash_range(k..=k);
                    let y = y.hash_range(k..=k);
                    break x.hash.cmp(&y.hash);
                };
                *x = x.range(k..);
                *y = y.range(k..);
            } else {
                break x.is_some().cmp(&y.is_some());
            }
        }
    }
}

impl<'a, Hasher> From<Vec<HashedRange<'a, Hasher>>> for HashedRangeChained<'a, Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn from(hashed: Vec<HashedRange<'a, Hasher>>) -> Self {
        Self {
            chained: hashed,
            _marker: PhantomData,
        }
    }
}

impl<'a, Hasher> HashedRangeChained<'a, Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    pub fn chain(mut self, x: HashedRange<'a, Hasher>) -> Self {
        self.chained.push(x);
        self
    }
    pub fn push(&mut self, x: HashedRange<'a, Hasher>) {
        self.chained.push(x);
    }
}

fn to_range<R>(range: R, ub: usize) -> RangeInclusive<usize>
where
    R: RangeBounds<usize>,
{
    let l = match range.start_bound() {
        Bound::Included(l) => *l,
        Bound::Excluded(l) => l + 1,
        Bound::Unbounded => 0,
    };
    let r = match range.end_bound() {
        Bound::Included(r) => r + 1,
        Bound::Excluded(r) => *r,
        Bound::Unbounded => ub,
    };
    l..=r
}

#[derive(Debug)]
pub struct Hashed<Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    len: usize,
    hash: Hasher::Hash,
    _marker: PhantomData<fn() -> Hasher>,
}

impl<Hasher> std::hash::Hash for Hashed<Hasher>
where
    Hasher: RollingHasher<Hash: std::hash::Hash> + ?Sized,
{
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.len.hash(state);
        self.hash.hash(state);
        self._marker.hash(state);
    }
}

impl<Hasher> Hashed<Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn new(len: usize, hash: Hasher::Hash) -> Self {
        Self {
            len,
            hash,
            _marker: PhantomData,
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn hash(&self) -> Hasher::Hash {
        self.hash
    }
    pub fn concat(&self, other: &Self) -> Self {
        Hasher::concat_hash(self, other)
    }
    pub fn pow(&self, n: usize) -> Self {
        let mut res = Hasher::empty_hash();
        let mut x = *self;
        let mut n = n;
        while n > 0 {
            if n & 1 == 1 {
                res = res.concat(&x);
            }
            n >>= 1;
            if n != 0 {
                x = x.concat(&x);
            }
        }
        res
    }
}

impl<Hasher> Clone for Hashed<Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn clone(&self) -> Self {
        *self
    }
}

impl<Hasher> Copy for Hashed<Hasher> where Hasher: RollingHasher + ?Sized {}

impl<Hasher> PartialEq for Hashed<Hasher>
where
    Hasher: RollingHasher + ?Sized,
{
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.hash == other.hash
    }
}

impl<Hasher> Eq for Hashed<Hasher> where Hasher: RollingHasher + ?Sized {}

pub struct HashedConcatenateOperation<H> {
    _marker: PhantomData<fn() -> H>,
}

impl<H> Magma for HashedConcatenateOperation<H>
where
    H: RollingHasher,
{
    type T = Hashed<H>;
    #[inline]
    fn operate(x: &Self::T, y: &Self::T) -> Self::T {
        x.concat(y)
    }
}

impl<H> Unital for HashedConcatenateOperation<H>
where
    H: RollingHasher,
{
    fn unit() -> Self::T {
        H::empty_hash()
    }
}

impl<H> Associative for HashedConcatenateOperation<H> where H: RollingHasher {}

#[derive(Debug)]
pub struct HashedGrid<H>
where
    H: RollingHasher + ?Sized,
{
    hashed: Vec<H::Hash>,
    row_pow: Vec<H::Hash>,
    col_pow: Vec<H::Hash>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HashedRect<T> {
    height: usize,
    width: usize,
    hash: T,
}

impl<H> HashedGrid<H>
where
    H: RollingHasher + ?Sized,
{
    pub fn height(&self) -> usize {
        self.row_pow.len() - 1
    }
    pub fn width(&self) -> usize {
        self.col_pow.len() - 1
    }
    pub fn is_empty(&self) -> bool {
        self.height() == 0 || self.width() == 0
    }
    pub fn hash_range<R, C>(&self, rows: R, cols: C) -> HashedRect<H::Hash>
    where
        R: RangeBounds<usize>,
        C: RangeBounds<usize>,
    {
        let (top, bottom) = to_range(rows, self.height()).into_inner();
        let (left, right) = to_range(cols, self.width()).into_inner();
        H::hash_rect(self, top..bottom, left..right)
    }
}

trait RollingHashRing: Ring {
    #[inline]
    fn mul_add(x: &Self::T, y: &Self::T, z: &Self::T) -> Self::T {
        Self::add(&Self::mul(x, y), z)
    }
    #[inline]
    fn sub_mul(x: &Self::T, y: &Self::T, z: &Self::T) -> Self::T {
        Self::sub(x, &Self::mul(y, z))
    }
}

impl RollingHashRing for Mersenne61 {
    #[inline]
    fn mul_add(x: &u64, y: &u64, z: &u64) -> u64 {
        let t = *x as u128 * *y as u128 + *z as u128;
        Self::add(&((t >> 61) as u64), &(t as u64 & Self::MOD))
    }
    #[inline]
    fn sub_mul(x: &u64, y: &u64, z: &u64) -> u64 {
        // Even when z = 0, the sum in mul_add is below MOD^2.
        Self::mul_add(y, &(Self::MOD - z), x)
    }
}

impl RollingHashRing for Gf2_63 {}

#[derive(Debug)]
struct RollingHashPrecalc<R>
where
    R: SemiRing,
{
    base: R::T,
    pow: Vec<R::T>,
}

impl<R> Default for RollingHashPrecalc<R>
where
    R: SemiRing<T: Default>,
{
    fn default() -> Self {
        Self {
            base: Default::default(),
            pow: Default::default(),
        }
    }
}

impl<R> RollingHashPrecalc<R>
where
    R: RollingHashRing,
{
    fn new(base: R::T) -> Self {
        Self {
            pow: vec![R::one(), base.clone()],
            base,
        }
    }
    fn ensure_pow(&mut self, len: usize) {
        if self.pow.len() <= len {
            self.pow.reserve(len - self.pow.len() + 1);
            advise_huge_pages(&mut self.pow);
            if self.pow.is_empty() {
                self.pow.extend([R::one(), self.base.clone()]);
            }
            // Splitting the exponent keeps each product independent of the previous one.
            for i in self.pow.len()..=len {
                self.pow
                    .push(R::mul(&self.pow[i / 2], &self.pow[i - i / 2]));
            }
        }
    }
    fn mul1_add(&self, x: &R::T, y: &R::T) -> R::T {
        R::mul_add(x, &self.base, y)
    }
    #[inline]
    fn power(&self, n: usize) -> R::T {
        self.pow
            .get(n)
            .cloned()
            .unwrap_or_else(|| self.sparse_power(n))
    }
    #[cold]
    fn sparse_power(&self, n: usize) -> R::T {
        <R::Multiplicative as Monoid>::pow(self.base.clone(), n)
    }
}

macro_rules! impl_rolling_hasher {
    (@inner $T:ident, $R:ty, [$($i:tt)*] [$($s:tt)*] [$a:tt $($tt:tt)*] [$k:tt $($j:tt)*]) => {
        impl_rolling_hasher!(@inner $T, $R, [$($i)* $k] [$($s)* ()] [$($tt)*] [$($j)*]);
    };
    (@inner $T:ident, $R:ty, [$($i:tt)+] [$($s:tt)+] [] [$len:tt $($j:tt)*]) => {
        #[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
        pub enum $T {}

        impl $T {
            fn __rolling_hash_local_key() -> &'static ::std::thread::LocalKey<::std::cell::Cell<[RollingHashPrecalc<$R>; $len]>> {
                ::std::thread_local!(
                    static __LOCAL_KEY: ::std::cell::Cell<[RollingHashPrecalc<$R>; $len]> = ::std::cell::Cell::new(Default::default())
                );
                &__LOCAL_KEY
            }
        }

        impl RollingHasher for $T {
            type T = <$R as SemiRing>::T;

            type Hash = [<$R as SemiRing>::T; $len];

            fn init_with_rng(len: usize, rng: &mut Xorshift) {
                Self::__rolling_hash_local_key().with(|cell| {
                    if unsafe{ (&*cell.as_ptr()).iter().all(|p| p.base == 0) } {
                        cell.set([$({ $s; RollingHashPrecalc::new(rng.rand(<$R>::MOD)) },)+]);
                    }
                });
                Self::ensure(len);
            }

            fn ensure(len: usize) {
                Self::__rolling_hash_local_key().with(|cell| {
                    unsafe {
                        let arr = &mut *cell.as_ptr();
                        $(arr[$i].ensure_pow(len);)+
                    }
                })
            }

            fn hash_sequence<I>(iter: I) -> HashedSequence<Self>
            where
                I: IntoIterator<Item = Self::T>,
            {
                let iter = iter.into_iter();
                let (lb, _) = iter.size_hint();
                let mut hashed = Vec::with_capacity(lb + 1);
                hashed.push([$({ $s; <$R>::zero() },)+]);
                unsafe {
                    Self::__rolling_hash_local_key().with(|cell| {
                        let arr = &*cell.as_ptr();
                        for item in iter {
                            let last = hashed.last().unwrap();
                            let h = [$(arr[$i].mul1_add(&last[$i], &item),)+];
                            hashed.push(h);
                        }
                    })
                };
                HashedSequence::new(hashed)
            }

            fn hash_substr(hashed: &[Self::Hash]) -> Hashed<Self> {
                let len = hashed.len() - 1;
                let h = unsafe {
                    Self::__rolling_hash_local_key().with(|cell| {
                        let arr = &*cell.as_ptr();
                        [$(<$R>::sub_mul(&hashed[len][$i], &hashed[0][$i], &arr[$i].power(len)),)+]
                    })
                };
                Hashed::new(len, h)
            }

            #[inline]
            fn concat_hash(x: &Hashed<Self>, y: &Hashed<Self>) -> Hashed<Self> {
                let len = y.len;
                let hash = unsafe {
                    Self::__rolling_hash_local_key().with(|cell| {
                        let arr = &*cell.as_ptr();
                        [$(<$R>::mul_add(&x.hash[$i], &arr[$i].power(len), &y.hash[$i]),)+]
                    })
                };
                Hashed::new(x.len + y.len, hash)
            }

            fn empty_hash() -> Hashed<Self> {
                Hashed::new(0, [$({ $s; <$R>::zero() },)+])
            }

            fn hash_element(x: Self::T) -> Hashed<Self> {
                Hashed::new(1, [x; $len])
            }

            fn hash_grid<I>(rows: I) -> HashedGrid<Self>
            where
                I: IntoIterator<Item: IntoIterator<Item = Self::T>>,
            {
                static BASES: std::sync::OnceLock<[[u64; $len]; 2]> = std::sync::OnceLock::new();
                let &[vertical, horizontal] = BASES.get_or_init(|| {
                    let mut rng = Xorshift::new();
                    std::array::from_fn(|_| std::array::from_fn(|_| rng.rand(<$R>::MOD)))
                });
                let zero = [<$R>::zero(); $len];
                let one = [<$R>::one(); $len];
                let mul_add = |a: Self::Hash, b: Self::Hash, c: Self::Hash| {
                    [$(<$R>::mul_add(&a[$i], &b[$i], &c[$i]),)+]
                };
                let rows = rows.into_iter();
                let height = rows.size_hint().0;
                let mut hashed = Vec::new();
                let mut stride = 1;
                for row in rows {
                    let start = hashed.len();
                    hashed.push(zero);
                    let mut prefix = zero;
                    for x in row {
                        prefix = mul_add(prefix, horizontal, [x; $len]);
                        hashed.push(prefix);
                    }
                    if start == 0 {
                        stride = hashed.len();
                        hashed.reserve(height * stride);
                        advise_huge_pages(&mut hashed);
                        hashed.extend_from_within(..);
                        hashed[..stride].fill(zero);
                    } else {
                        assert_eq!(hashed.len() - start, stride);
                        let (top, bottom) = hashed.split_at_mut(start);
                        for (a, b) in top[start - stride..].iter().zip(bottom) {
                            *b = mul_add(*a, vertical, *b);
                        }
                    }
                }
                if hashed.is_empty() {
                    hashed.push(zero);
                }
                let powers = |base, len| {
                    std::iter::successors(Some(one), |&p| Some(mul_add(p, base, zero)))
                        .take(len)
                        .collect()
                };
                let row_pow = powers(vertical, hashed.len() / stride);
                let col_pow = powers(horizontal, stride);
                HashedGrid { hashed, row_pow, col_pow }
            }

            #[inline]
            fn hash_rect(
                grid: &HashedGrid<Self>,
                rows: Range<usize>,
                cols: Range<usize>,
            ) -> HashedRect<Self::Hash> {
                assert!(cols.end <= grid.width());
                let (height, width) = (rows.end - rows.start, cols.end - cols.start);
                let (row_pow, col_pow) = (&grid.row_pow[height], &grid.col_pow[width]);
                let prefix = |row: usize| {
                    let start = row * grid.col_pow.len();
                    let (l, r) = (&grid.hashed[start + cols.start], &grid.hashed[start + cols.end]);
                    [$(<$R>::sub_mul(&r[$i], &l[$i], &col_pow[$i]),)+]
                };
                let (top, bottom) = (prefix(rows.start), prefix(rows.end));
                let hash = [$(<$R>::sub_mul(&bottom[$i], &top[$i], &row_pow[$i]),)+];
                HashedRect { height, width, hash }
            }
        }
    };
    ($T:ident, $R:ty, [$($tt:tt)+]) => {
        impl_rolling_hasher!(@inner $T, $R, [] [] [$($tt)+] [0 1 2 3 4 5 6 7 8 9]);
    };
}

impl_rolling_hasher!(Mersenne61x1, Mersenne61, [_]);
impl_rolling_hasher!(Mersenne61x2, Mersenne61, [_ _]);
impl_rolling_hasher!(Mersenne61x3, Mersenne61, [_ _ _]);
impl_rolling_hasher!(Gf2_63x1, Gf2_63, [_]);
impl_rolling_hasher!(Gf2_63x2, Gf2_63, [_ _]);
impl_rolling_hasher!(Gf2_63x3, Gf2_63, [_ _ _]);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::ReverseOperation,
        data_structure::SegmentTree,
        tools::{
            WithEmptySegment, Xorshift,
            testutil::{exhaustive_sequences, integer_cases, sequence_cases},
        },
    };
    use std::collections::HashMap;

    #[test]
    fn test_rolling_hash() {
        const N: usize = 200;
        let mut rng = Xorshift::default();
        let a: Vec<_> = rng.random_iter(0..10u64).take(N).collect();
        Mersenne61x3::init_with_rng(N, &mut rng);
        let h = Mersenne61x3::hash_sequence(a.iter().copied());
        for k in 1..=N {
            for l1 in 0..=N - k {
                for l2 in 0..=N - k {
                    assert_eq!(
                        a[l1..l1 + k] == a[l2..l2 + k],
                        h.range(l1..l1 + k) == h.range(l2..l2 + k),
                        "a1: {:?}, a2: {:?}",
                        &a[l1..l1 + k],
                        &a[l2..l2 + k]
                    );
                }
            }
        }
    }

    #[test]
    fn test_rolling_hash_limited_precalc() {
        const N: usize = 200;
        let mut rng = Xorshift::default();
        let a: Vec<_> = rng.random_iter(0..10u64).take(N).collect();
        Mersenne61x3::init_with_rng(0, &mut rng);
        let h = Mersenne61x3::hash_sequence(a.iter().copied());
        for k in 1..=N {
            for l1 in 0..=N - k {
                for l2 in 0..=N - k {
                    assert_eq!(
                        a[l1..l1 + k] == a[l2..l2 + k],
                        h.range(l1..l1 + k) == h.range(l2..l2 + k)
                    );
                }
            }
        }
    }

    #[test]
    fn test_rolling_hash_concat() {
        const MAX_LEN: usize = 1024;
        let mut input_rng = Xorshift::default();
        let mut rng = Xorshift::default();
        Mersenne61x3::init_with_rng(0, &mut rng);
        for precalc in [0, MAX_LEN] {
            Mersenne61x3::ensure(precalc);
            for values in sequence_cases(&mut input_rng, 0..=Mersenne61::MOD - 1, 0..=MAX_LEN) {
                let hashed = Mersenne61x3::hash_sequence(values.iter().copied());
                let expected = hashed.hash_range(..);
                for split in 0..=values.len() {
                    let left = hashed.hash_range(..split);
                    let right =
                        Mersenne61x3::hash_sequence(values[split..].iter().copied()).hash_range(..);
                    assert_eq!(
                        left.concat(&right),
                        expected,
                        "precalc={precalc}, split={split}, values={values:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_rolling_hash_pow() {
        const N: usize = 20;
        let mut rng = Xorshift::default();
        let a: Vec<_> = rng.random_iter(0..10u64).take(N).collect();
        Mersenne61x3::init_with_rng(N, &mut rng);
        for k in 0..=N {
            for l in 0..=N - k {
                let a = &a[l..l + k];
                for n in 0..=N {
                    let b = a.repeat(n);
                    let ha = Mersenne61x3::hash_sequence(a.iter().copied())
                        .hash_range(..)
                        .pow(n);
                    let hb = Mersenne61x3::hash_sequence(b.iter().copied()).hash_range(..);
                    assert_eq!(ha, hb);
                }
            }
        }
        let zero = Mersenne61x3::hash_sequence([0]).hash_range(..);
        for n in integer_cases(0usize..=usize::MAX) {
            assert_eq!(zero.pow(n), Hashed::new(n, [0; 3]));
        }
    }

    #[test]
    fn test_hashed_concatenate_operation() {
        type H = Mersenne61x2;
        type Op = HashedConcatenateOperation<H>;
        let mut rng = Xorshift::default();
        H::init_with_rng(16, &mut rng);
        let leaf = |x| {
            let h = H::hash_element(x);
            assert_eq!((h.len(), h.hash()), (1, [x; 2]));
            (h, h)
        };
        let values = 0..=Mersenne61::MOD - 1;
        for mut s in sequence_cases(&mut Xorshift::default(), values.clone(), 0..=1280) {
            let mut tree = SegmentTree::<(Op, ReverseOperation<Op>)>::from_vec(
                s.iter().copied().map(leaf).collect(),
            );
            assert_eq!(
                tree.fold(..),
                (
                    H::hash_sequence(s.iter().copied()).hash_range(..),
                    H::hash_sequence(s.iter().rev().copied()).hash_range(..)
                )
            );
            for i in 0..s.len() {
                s[i] = rng.random(values.clone());
                tree.set(i, leaf(s[i]));
                let (l, r) = rng.random(WithEmptySegment(s.len()));
                let (forward, backward) = tree.fold(l..r);
                assert_eq!(
                    forward,
                    H::hash_sequence(s[l..r].iter().copied()).hash_range(..)
                );
                assert_eq!(
                    backward,
                    H::hash_sequence(s[l..r].iter().rev().copied()).hash_range(..)
                );
            }
        }
    }

    #[test]
    fn test_hash_grid() {
        let ranges = |n| (0..=n).flat_map(move |l| (l..=n).map(move |r| (l, r)));
        let mut rectangles = HashMap::new();
        let mut hashes = HashMap::new();
        for h in 0..=4 {
            for w in 0..=4 {
                if (h == 0 && w != 0) || h * w > 12 {
                    continue;
                }
                for a in exhaustive_sequences([0, Mersenne61::MOD - 1], h * w..=h * w) {
                    let rows = (0..h).map(|i| a[i * w..][..w].iter().copied());
                    let grid = Mersenne61x2::hash_grid(rows);
                    assert_eq!((grid.height(), grid.width()), (h, w));
                    assert_eq!(grid.is_empty(), a.is_empty());
                    for (i, j) in ranges(h) {
                        for (l, r) in ranges(w) {
                            let bits = (i..j)
                                .flat_map(|row| &a[row * w + l..row * w + r])
                                .fold(0, |b, &x| 2 * b + usize::from(x != 0));
                            let rect = (j - i, r - l, bits);
                            let hash = grid.hash_range(i..j, l..r);
                            assert_eq!(*rectangles.entry(hash).or_insert(rect), rect);
                            assert_eq!(*hashes.entry(rect).or_insert(hash), hash);
                        }
                    }
                }
            }
        }
        let a = [[1, 2, 3], [4, 5, 6]];
        let grid = Gf2_63x3::hash_grid(a.into_iter().filter(|_| true));
        assert_eq!(
            grid.hash_range(..=1, 1..),
            Gf2_63x3::hash_grid([[2, 3], [5, 6]]).hash_range(.., ..)
        );
    }

    #[test]
    fn test_mersenne61_mul_add_sub_mul() {
        let m = Mersenne61::MOD as u128;
        for x in [0, 1, Mersenne61::MOD - 1] {
            for y in [0, 1, Mersenne61::MOD - 1] {
                for z in [0, 1, Mersenne61::MOD - 1] {
                    let (a, b, c) = (x as u128, y as u128, z as u128);
                    assert_eq!(Mersenne61::mul_add(&x, &y, &z) as u128, (a * b + c) % m);
                    assert_eq!(
                        Mersenne61::sub_mul(&x, &y, &z) as u128,
                        (a + m - b * c % m) % m
                    );
                }
            }
        }
    }
}
