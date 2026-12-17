use super::{Complex, Zero};
use std::ops::{Mul, Sub};

/// One-based peeling depth, including points on edges and duplicates.
pub fn convex_layers<T>(ps: &[Complex<T>]) -> Vec<usize>
where
    T: Copy + Ord + Zero + Sub<Output = T> + Mul<Output = T>,
{
    let mut order: Vec<_> = ps.iter().copied().zip(0..).collect();
    order.sort_unstable_by_key(|p| p.0);
    let mut points = Vec::with_capacity(ps.len());
    for &(p, _) in &order {
        if points.last() != Some(&p) {
            points.push(p);
        }
    }
    let n = points.len();
    let mut depth = vec![0; n];
    let mut upper = HullPeeling::<_, false>::new(&points);
    let mut lower = HullPeeling::<_, true>::new(&points);
    let mut ids = Vec::new();
    let mut live = vec![(1u64 << BLOCK) - 1; n.div_ceil(BLOCK)];
    if !n.is_multiple_of(BLOCK) {
        *live.last_mut().unwrap() = (1 << (n % BLOCK)) - 1;
    }
    for d in 1..=n {
        let (mut a, mut b) = (upper.nodes[1].first as usize, lower.nodes[1].first as usize);
        if a == n {
            break;
        }
        ids.clear();
        while a < n || b < n {
            let i = a.min(b);
            let block = i / BLOCK;
            if ids.last() != Some(&block) {
                ids.push(block);
            }
            live[block] &= !(1 << (i % BLOCK));
            depth[i] = d;
            if i == a {
                a = upper.links[i][1] as usize;
            }
            if i == b {
                b = lower.links[i][1] as usize;
            }
        }
        remove_vertex(&mut upper, &mut lower, 1, 0, live.len(), &ids, &live);
    }
    let mut ans = vec![0; ps.len()];
    let mut k = 0;
    for (p, i) in order {
        if p != points[k] {
            k += 1;
        }
        ans[i] = depth[k];
    }
    ans
}

// Only the two links replaced by the bridge are saved at an internal node.
#[derive(Clone, Copy)]
struct Chain {
    first: u32,
    last: u32,
    bridge: u32,
    hidden: [u32; 2],
}

struct HullPeeling<'a, T, const LOWER: bool> {
    ps: &'a [Complex<T>],
    nodes: Vec<Chain>,
    links: Vec<[u32; 2]>,
}

const BLOCK: usize = 32;

impl<'a, T, const LOWER: bool> HullPeeling<'a, T, LOWER>
where
    T: Copy + Ord + Zero + Sub<Output = T> + Mul<Output = T>,
{
    fn new(ps: &'a [Complex<T>]) -> Self {
        let n = ps.len();
        let mut s = Self {
            ps,
            nodes: vec![
                Chain {
                    first: n as u32,
                    last: n as u32,
                    bridge: n as u32,
                    hidden: [n as u32; 2]
                };
                2 * n.div_ceil(BLOCK).next_power_of_two()
            ],
            links: vec![[n as u32; 2]; n],
        };
        s.build(1, 0, n.div_ceil(BLOCK));
        s
    }

    fn build(&mut self, k: usize, l: usize, r: usize) {
        if r - l <= 1 {
            let len = self.ps.len().saturating_sub(l * BLOCK).min(BLOCK);
            self.leaf(k, l * BLOCK, (1u64 << len) - 1, true);
            return;
        }
        let m = l.midpoint(r);
        self.build(2 * k, l, m);
        self.build(2 * k + 1, m, r);
        let [a, b] = self.tangent::<false>(
            self.nodes[k * 2].first as usize,
            self.nodes[k * 2 + 1].first as usize,
        );
        self.join(k, a, b);
    }

    fn leaf(&mut self, k: usize, l: usize, mut mask: u64, init: bool) {
        let n = self.ps.len();
        // At a leaf the saved mask marks the vertices of the previous chain.
        let visible = self.nodes[k].hidden[1] as u64;
        if !init && visible & !mask == 0 {
            return;
        }

        let gone = visible & !mask;
        let before = if init {
            0
        } else {
            visible & ((1 << gone.trailing_zeros()) - 1)
        };
        let after = if init {
            0
        } else {
            visible & !((1 << (gone.ilog2() + 1)) - 1)
        };
        let mut hull = before | after;
        let lo = if before == 0 {
            0
        } else {
            before.ilog2() as usize
        };
        let hi = if after == 0 {
            BLOCK - 1
        } else {
            after.trailing_zeros() as usize
        };
        mask &= ((2 << hi) - 1) & !((1 << lo) - 1);

        let mut st = [0usize; BLOCK];
        let mut size = 0;
        while mask > 0 {
            let i = l + mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let p = self.ps[i];
            while size >= 2 {
                let (a, b) = (self.ps[st[size - 2]], self.ps[st[size - 1]]);
                let z = (b - a).cross(p - a);
                if if LOWER {
                    z >= T::zero()
                } else {
                    z <= T::zero()
                } {
                    break;
                }
                size -= 1;
            }
            st[size] = i;
            size += 1;
        }
        let mut last = if before == 0 {
            n
        } else {
            self.links[l + lo][0] as usize
        };
        let tail = if after == 0 {
            n
        } else {
            self.links[l + hi][1] as usize
        };
        for &i in &st[..size] {
            hull |= 1 << (i - l);
            self.links[i] = [last as u32, n as u32];
            if last < n {
                self.links[last][1] = i as u32;
            }
            last = i;
        }
        self.nodes[k].hidden[1] = hull as u32;
        if before == 0 {
            self.nodes[k].first = if size == 0 { n } else { st[0] } as u32;
        }
        if after == 0 {
            self.nodes[k].last = last as u32;
        } else {
            self.links[last][1] = tail as u32;
        }
    }

    fn tangent<const REV: bool>(&self, mut a: usize, mut b: usize) -> [usize; 2] {
        let n = self.ps.len();
        let ok = |z: T| {
            if REV != LOWER {
                z >= T::zero()
            } else {
                z <= T::zero()
            }
        };
        loop {
            let u = self.links[a][usize::from(!REV)] as usize;
            let v = self.links[b][usize::from(!REV)] as usize;
            if u == n && v == n {
                break;
            }
            let p = self.ps[b] - self.ps[a];
            if v == n || u != n && ok((self.ps[u] - self.ps[a]).cross(self.ps[v] - self.ps[b])) {
                if !ok((self.ps[u] - self.ps[a]).cross(p)) {
                    break;
                }
                a = u;
            } else {
                if ok(p.cross(self.ps[v] - self.ps[b])) {
                    break;
                }
                b = v;
            }
        }
        if REV { [b, a] } else { [a, b] }
    }

    fn join(&mut self, k: usize, a: usize, b: usize) {
        self.nodes[k] = Chain {
            first: self.nodes[k * 2].first,
            last: self.nodes[k * 2 + 1].last,
            bridge: a as u32,
            hidden: [self.links[a][1], self.links[b][0]],
        };
        self.links[a][1] = b as u32;
        self.links[b][0] = a as u32;
    }

    fn open<const RIGHT: bool>(&mut self, k: usize, live: &[u64]) -> (usize, usize, bool) {
        let n = self.ps.len();
        let mut a = self.nodes[k].bridge as usize;
        let mut b = n;
        let mut repair = false;
        if a < n {
            b = self.links[a][1] as usize;
            self.links[a][1] = self.nodes[k].hidden[0];
            self.links[b][0] = self.nodes[k].hidden[1];
            let p = if RIGHT { &mut b } else { &mut a };
            repair = live[*p / BLOCK] & (1 << (*p % BLOCK)) == 0;
            // An old tangent endpoint that survives stays on its child hull.
            while *p < n && live[*p / BLOCK] & (1 << (*p % BLOCK)) == 0 {
                *p = self.links[*p][usize::from(!RIGHT)] as usize;
            }
        }
        (a, b, repair)
    }

    fn close<const RIGHT: bool>(&mut self, k: usize, (mut a, mut b, repair): (usize, usize, bool)) {
        let n = self.ps.len();
        let (u, v) = (self.nodes[2 * k], self.nodes[2 * k + 1]);
        if u.first as usize == n || v.first as usize == n {
            let c = if u.first as usize == n { v } else { u };
            self.nodes[k] = Chain {
                bridge: n as u32,
                ..c
            };
        } else {
            if repair {
                [a, b] = if RIGHT {
                    self.tangent::<false>(a, if b == n { v.first as usize } else { b })
                } else {
                    self.tangent::<true>(b, if a == n { u.last as usize } else { a })
                };
            }
            self.join(k, a, b);
        }
    }
}

fn remove_vertex<T>(
    u: &mut HullPeeling<T, false>,
    v: &mut HullPeeling<T, true>,
    k: usize,
    l: usize,
    r: usize,
    ids: &[usize],
    live: &[u64],
) where
    T: Copy + Zero + Ord + Mul<Output = T> + Sub<Output = T>,
{
    if r - l <= 1 {
        u.leaf(k, l * BLOCK, live[l], false);
        v.leaf(k, l * BLOCK, live[l], false);
        return;
    }
    let m = l.midpoint(r);
    let at = if ids[0] >= m {
        0
    } else if ids[ids.len() - 1] < m {
        ids.len()
    } else {
        ids.partition_point(|&i| i < m)
    };
    if at > 0 {
        let a = u.open::<false>(k, live);
        let b = v.open::<false>(k, live);
        remove_vertex(u, v, k * 2, l, m, &ids[..at], live);
        u.close::<false>(k, a);
        v.close::<false>(k, b);
    }
    if at < ids.len() {
        let a = u.open::<true>(k, live);
        let b = v.open::<true>(k, live);
        remove_vertex(u, v, k * 2 + 1, m, r, &ids[at..], live);
        u.close::<true>(k, a);
        v.close::<true>(k, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geometry::convex_hull_boundary, tools::Xorshift};

    #[test]
    fn test_layers() {
        let mut rng = Xorshift::default();
        for n in 0..=256 {
            for span in [1, 7, 10000] {
                let ps: Vec<_> = (0..n)
                    .map(|_| {
                        Complex::new(
                            i64::MIN + rng.rand(span) as i64,
                            i64::MAX - rng.rand(span) as i64,
                        )
                    })
                    .collect();
                let mut left = ps.clone();
                let mut expected = vec![0; n];
                for d in 1..=n {
                    if left.is_empty() {
                        break;
                    }
                    let mut hull = convex_hull_boundary(left.clone());
                    hull.sort_unstable();
                    for (i, p) in ps.iter().enumerate() {
                        if hull.binary_search(p).is_ok() {
                            expected[i] = d;
                        }
                    }
                    left.retain(|p| hull.binary_search(p).is_err());
                }
                assert_eq!(convex_layers(&ps), expected);
            }
        }
    }

    #[test]
    fn nested_squares() {
        let mut rng = Xorshift::default();
        for r in 0..=30i32 {
            let mut ps: Vec<_> = (-r..=r)
                .flat_map(|x| (-r..=r).map(move |y| Complex::new(x, y)))
                .collect();
            ps.extend_from_within(..=r as usize);
            rng.shuffle(&mut ps);
            let depths = convex_layers(&ps);
            assert_eq!(depths.len(), ps.len());
            for (p, d) in ps.iter().zip(depths) {
                assert_eq!(d, (r - p.re.abs().max(p.im.abs()) + 1) as usize);
            }
        }
    }
}
