use super::{URational, Unsigned};
use std::mem::swap;

pub trait SternBrocotTree: From<URational<Self::T>> + FromIterator<Self::T> {
    type T: Unsigned;

    fn root() -> Self;

    fn is_root(&self) -> bool;

    fn eval(&self) -> URational<Self::T>;

    fn down_left(&mut self, count: Self::T);

    fn down_right(&mut self, count: Self::T);

    /// Returns the remaining count after moving up.
    fn up(&mut self, count: Self::T) -> Self::T;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SbtNode<T>
where
    T: Unsigned,
{
    pub l: URational<T>,
    pub r: URational<T>,
}

#[derive(Clone, Debug, Eq, PartialEq, Default)]
pub struct SbtPath<T>
where
    T: Unsigned,
{
    pub path: Vec<T>,
}

impl<T> From<URational<T>> for SbtNode<T>
where
    T: Unsigned,
{
    fn from(r: URational<T>) -> Self {
        SbtPath::runs(r).collect()
    }
}

impl<T> FromIterator<T> for SbtNode<T>
where
    T: Unsigned,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let mut node = SbtNode::root();
        for (i, count) in iter.into_iter().enumerate() {
            if i % 2 == 0 {
                node.down_right(count);
            } else {
                node.down_left(count);
            }
        }
        node
    }
}

impl<T> From<URational<T>> for SbtPath<T>
where
    T: Unsigned,
{
    fn from(r: URational<T>) -> Self {
        Self {
            path: Self::runs(r).collect(),
        }
    }
}

impl<T> FromIterator<T> for SbtPath<T>
where
    T: Unsigned,
{
    fn from_iter<I>(iter: I) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let mut path = SbtPath::root();
        for (i, count) in iter.into_iter().enumerate() {
            if i % 2 == 0 {
                path.down_right(count);
            } else {
                path.down_left(count);
            }
        }
        path
    }
}

impl<T> IntoIterator for SbtPath<T>
where
    T: Unsigned,
{
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.path.into_iter()
    }
}

impl<'a, T> IntoIterator for &'a SbtPath<T>
where
    T: Unsigned,
{
    type Item = T;
    type IntoIter = std::iter::Cloned<std::slice::Iter<'a, T>>;

    fn into_iter(self) -> Self::IntoIter {
        self.path.iter().cloned()
    }
}

impl<T> SternBrocotTree for SbtNode<T>
where
    T: Unsigned,
{
    type T = T;

    fn root() -> Self {
        Self {
            l: URational::new(T::zero(), T::one()),
            r: URational::new(T::one(), T::zero()),
        }
    }

    fn is_root(&self) -> bool {
        self.l.num.is_zero() && self.r.den.is_zero()
    }

    fn eval(&self) -> URational<Self::T> {
        URational::new_unchecked(self.l.num + self.r.num, self.l.den + self.r.den)
    }

    fn down_left(&mut self, count: Self::T) {
        self.r.num += self.l.num * count;
        self.r.den += self.l.den * count;
    }

    fn down_right(&mut self, count: Self::T) {
        self.l.num += self.r.num * count;
        self.l.den += self.r.den * count;
    }

    fn up(&mut self, mut count: Self::T) -> Self::T {
        while count > T::zero() && !self.is_root() {
            if self.l.den > self.r.den {
                let x = count.min(self.l.num / self.r.num);
                count -= x;
                self.l.num -= self.r.num * x;
                self.l.den -= self.r.den * x;
            } else {
                let x = count.min(self.r.den / self.l.den);
                count -= x;
                self.r.num -= self.l.num * x;
                self.r.den -= self.l.den * x;
            }
        }
        count
    }
}

impl<T> SternBrocotTree for SbtPath<T>
where
    T: Unsigned,
{
    type T = T;

    fn root() -> Self {
        Self::default()
    }

    fn is_root(&self) -> bool {
        self.path.is_empty()
    }

    fn eval(&self) -> URational<Self::T> {
        self.to_node().eval()
    }

    fn down_left(&mut self, count: Self::T) {
        if count.is_zero() {
            return;
        }
        if self.path.len().is_multiple_of(2) {
            if let Some(last) = self.path.last_mut() {
                *last += count;
            } else {
                self.path.push(T::zero());
                self.path.push(count);
            }
        } else {
            self.path.push(count);
        }
    }

    fn down_right(&mut self, count: Self::T) {
        if count.is_zero() {
            return;
        }
        if self.path.len().is_multiple_of(2) {
            self.path.push(count);
        } else {
            *self.path.last_mut().unwrap() += count;
        }
    }

    fn up(&mut self, mut count: Self::T) -> Self::T {
        while let Some(last) = self.path.last_mut() {
            let x = count.min(*last);
            *last -= x;
            count -= x;
            if !last.is_zero() {
                break;
            }
            self.path.pop();
        }
        count
    }
}

impl<T> SbtNode<T>
where
    T: Unsigned,
{
    pub fn to_path(&self) -> SbtPath<T> {
        self.eval().into()
    }
    pub fn lca<I, J>(path1: I, path2: J) -> Self
    where
        I: IntoIterator<Item = T>,
        J: IntoIterator<Item = T>,
    {
        let mut node = SbtNode::root();
        for (i, (count1, count2)) in path1.into_iter().zip(path2).enumerate() {
            let count = count1.min(count2);
            if i % 2 == 0 {
                node.down_right(count);
            } else {
                node.down_left(count);
            }
            if count1 != count2 {
                break;
            }
        }
        node
    }

    pub fn ancestor(r: URational<T>, mut depth: T) -> Option<Self> {
        let mut node = Self::root();
        for (i, count) in SbtPath::runs(r).enumerate() {
            let step = count.min(depth);
            if i % 2 == 0 {
                node.down_right(step);
            } else {
                node.down_left(step);
            }
            depth -= step;
            if depth.is_zero() {
                break;
            }
        }
        depth.is_zero().then_some(node)
    }

    /// Tight bounds with numerator and denominator at most `n > 0`.
    /// Both endpoints equal the target if it is representable.
    pub fn approximate(target: URational<T>, n: T) -> Self {
        assert!(!n.is_zero());
        let mut node = Self::root();
        let (mut a, mut b) = (target.num, target.den);
        let inverted = a < b;
        if inverted {
            swap(&mut a, &mut b);
        }
        let mut right = true;
        while !b.is_zero() {
            // On [1, infinity] the numerator reaches the bound first.
            let (q, rem) = if a - b < b {
                (T::one(), a - b)
            } else {
                (a / b, a % b)
            };
            let (from, by) = if right {
                (node.l.num, node.r.num)
            } else {
                (node.r.num, node.l.num)
            };
            // This convergent is bounded by the original numerator.
            if from + q * by > n {
                let limit = (n - from) / by;
                if right {
                    node.down_right(limit);
                } else {
                    node.down_left(limit);
                }
                break;
            }
            if right {
                node.down_right(q);
            } else {
                node.down_left(q);
            }
            (a, b) = (b, rem);
            right = !right;
        }
        if b.is_zero() {
            if right {
                node.l = node.r;
            } else {
                node.r = node.l;
            }
        }
        if inverted {
            swap(&mut node.l.num, &mut node.r.den);
            swap(&mut node.l.den, &mut node.r.num);
        }
        node
    }

    /// A fraction of minimum denominator strictly between `l < r`.
    /// The numerator and denominator of the result must fit in `T`.
    pub fn simplest_between(mut l: URational<T>, mut r: URational<T>) -> URational<T> {
        let mut node = Self::root();
        loop {
            if l.num >= l.den {
                let k = l.num / l.den;
                node.down_right(k);
                l.num %= l.den;
                r.num -= k * r.den;
            } else if r.num <= r.den {
                let k = r.den / r.num;
                node.down_left(k);
                r.den %= r.num;
                l.den -= k * l.num;
            } else {
                return node.eval();
            }
        }
    }
}

impl<T> SbtPath<T>
where
    T: Unsigned,
{
    pub fn to_node(&self) -> SbtNode<T> {
        self.path.iter().cloned().collect()
    }
    pub fn depth(&self) -> T {
        self.path.iter().cloned().sum()
    }

    /// Alternating right and left run lengths, starting with a possibly empty right run.
    pub fn runs(r: URational<T>) -> impl Iterator<Item = T> {
        let (mut a, mut b) = (r.num, r.den);
        assert!(!a.is_zero() && !b.is_zero(), "rational must be positive");
        std::iter::from_fn(move || {
            if b.is_zero() {
                return None;
            }
            let q;
            if a >= b && a - b < b {
                q = T::one();
                (a, b) = (b, a - b);
            } else {
                q = a / b;
                (a, b) = (b, a % b);
            }
            if b.is_zero() {
                (!q.is_one()).then(|| q - T::one())
            } else {
                Some(q)
            }
        })
    }
}

pub fn rational_binary_search<T>(mut f: impl FnMut(&URational<T>) -> bool, n: T) -> SbtNode<T>
where
    T: Unsigned,
{
    let mut node = SbtNode::root();
    let lb = f(&node.l);
    let rb = f(&node.r);
    assert_ne!(lb, rb, "f(0/1) and f(1/0) must be different");
    let two = T::one() + T::one();
    while node.l.num + node.r.num <= n && node.l.den + node.r.den <= n {
        {
            let mut k = T::one();
            loop {
                let old = node.l;
                node.down_right(k);
                if node.l.num > n || node.l.den > n || f(&node.l) != lb {
                    node.l = old;
                    break;
                }
                k *= two;
            }
            while k > T::one() {
                k /= two;
                let old = node.l;
                node.down_right(k);
                if node.l.num > n || node.l.den > n || f(&node.l) != lb {
                    node.l = old;
                }
            }
        }
        {
            let mut k = T::one();
            loop {
                let old = node.r;
                node.down_left(k);
                if node.r.num > n || node.r.den > n || f(&node.r) != rb {
                    node.r = old;
                    break;
                }
                k *= two;
            }
            while k > T::one() {
                k /= two;
                let old = node.r;
                node.down_left(k);
                if node.r.num > n || node.r.den > n || f(&node.r) != rb {
                    node.r = old;
                }
            }
        }
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;

    #[test]
    fn test_sbt_path_encode_decode() {
        for a in 1u32..50 {
            for b in 1u32..50 {
                let r = URational::new(a, b);
                let path = SbtPath::from(r);
                let node = path.to_node();
                assert_eq!(node.eval(), r);
            }
        }
    }

    #[test]
    fn test_sbt_explore() {
        let mut rng = Xorshift::default();
        for _ in 0..10000 {
            let mut node = SbtNode::<u128>::root();
            let mut path = SbtPath::<u128>::root();
            for _ in 0..30 {
                match rng.random(0..3) {
                    0 => {
                        let count = rng.random(0..=100);
                        node.down_left(count);
                        path.down_left(count);
                    }
                    1 => {
                        let count = rng.random(0..=100);
                        node.down_right(count);
                        path.down_right(count);
                    }
                    _ => {
                        let count = rng.random(0..=100);
                        let r1 = path.up(count);
                        let r2 = node.up(count);
                        assert_eq!(r1, r2);
                    }
                }
                assert_eq!(node, path.to_node());
                assert_eq!(node.eval(), path.eval());
                assert_eq!(node.is_root(), path.is_root());
                assert_eq!(node.to_path(), path);
                assert_eq!(node, path.to_node());
            }
        }
    }

    #[test]
    fn test_rational_binary_search() {
        let mut rng = Xorshift::default();
        for _ in 0..200 {
            let n = rng.rand(100) + 1;
            let target = URational::new(rng.rand(1_000_000_000), rng.rand(1_000_000_000) + 1);
            let node = rational_binary_search(|candidate| &target < candidate, n);

            assert!(target >= node.l);
            assert!(target < node.r);
            assert!(node.l.num <= n && node.l.den <= n);
            assert!(node.r.num <= n && node.r.den <= n);

            let candidates: Vec<_> = (0..=n)
                .flat_map(|a| (1..=n).map(move |b| URational::new(a, b)))
                .collect();

            let expected_left = candidates
                .iter()
                .copied()
                .filter(|q| q <= &target)
                .max()
                .unwrap_or_else(|| URational::new_unchecked(0, 1));
            assert_eq!(node.l, expected_left);

            let expected_right = candidates
                .iter()
                .copied()
                .filter(|q| &target < q)
                .min()
                .unwrap_or_else(|| URational::new_unchecked(1, 0));
            assert_eq!(node.r, expected_right);
        }
    }

    #[test]
    fn test_approximate() {
        let mut rng = Xorshift::default();
        for n in (1..=24u64).chain([64, 100]) {
            let mut values: Vec<_> = (0..=n)
                .flat_map(|a| (1..=n).map(move |b| URational::new(a, b)))
                .collect();
            values.push(URational::new(1, 0));
            values.sort_unstable();
            values.dedup();
            let small = (0..=80).flat_map(|a| (1..=80).map(move |b| (a, b)));
            let large: Vec<_> = (0..64)
                .map(|_| {
                    (
                        rng.random(0..1_000_000_000u64),
                        rng.random(1..=1_000_000_000u64),
                    )
                })
                .collect();
            for (a, b) in small.chain(large) {
                let x = URational::new_unchecked(a, b);
                let bounds = SbtNode::approximate(x, n);
                assert_eq!(bounds.l, values[values.partition_point(|&r| r <= x) - 1]);
                assert_eq!(bounds.r, values[values.partition_point(|&r| r < x)]);
            }
        }
        let x = URational::new_unchecked(u64::MAX, u64::MAX - 1);
        let exact = SbtNode::approximate(x, u64::MAX);
        assert_eq!((exact.l, exact.r), (x, x));
    }

    #[test]
    fn test_simplest_between() {
        for n in 1..=24u32 {
            let mut values: Vec<_> = (0..=n)
                .flat_map(|a| (1..=n).map(move |b| URational::new(a, b)))
                .collect();
            values.push(URational::new(1, 0));
            values.sort_unstable();
            values.dedup();
            for (i, &l) in values.iter().enumerate() {
                for &r in &values[i + 1..] {
                    let result = SbtNode::simplest_between(l, r);
                    assert!(l < result && result < r);
                    for d in 1..result.den {
                        assert!(URational::new_unchecked(l.num * d / l.den + 1, d) >= r);
                    }
                }
            }
        }
    }

    #[test]
    fn test_ancestor() {
        for a in 1..=128u32 {
            for b in 1..=128 {
                let r = URational::new_unchecked(a, b);
                let mut node = SbtNode::root();
                let (mut x, mut y) = (a, b);
                let mut depth = 0;
                while x != y {
                    assert_eq!(SbtNode::ancestor(r, depth), Some(node));
                    if x < y {
                        y -= x;
                        node.down_left(1);
                    } else {
                        x -= y;
                        node.down_right(1);
                    }
                    depth += 1;
                }
                assert_eq!(SbtNode::from(r), node);
                assert_eq!(SbtNode::ancestor(r, depth), Some(node));
                assert_eq!(SbtNode::ancestor(r, depth + 1), None);
            }
        }
    }
}
