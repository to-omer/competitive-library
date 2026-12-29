/// solve with Mo's algorithm
///
/// arg:
/// - lr: slice of pair of usize
/// - (l, r): ident of current pair
/// - incl: |i| expr: del i, l+=1 (post)
/// - decl: |i| expr: add i, l-=1 (pre)
/// - incr: |i| expr: add i, r+=1 (post)
/// - decr: |i| expr: del i, r-=1 (pre)
/// - answer: |i| expr: answer i-th pair of lr
///
/// incr and decr can be omitted, if simultaneous
///
/// `rollback; lr, |range| add_left, |range| add_right, reset, save,
/// |s, range| restore, |i| answer` uses only additions. Each block starts
/// empty after `reset`. Append the right range, save the state, then prepend
/// the left range (iterate in reverse for individual pushes to the front).
/// After each answer, restore receives the saved state and the temporary
/// left range, which can be empty. Uses O(queries) extra space.
///
/// `updates; lrt, (l, r, t), |i| incl, |i| decl, |i| incr, |i| decr,
/// |j| apply, |j| undo, |i| answer` takes triples (left, right, update count).
/// Start at time zero. Apply or undo update j both in the array and, if
/// affected, in the current half-open interval l..r. The final time is unspecified.
///
/// ```
/// # use competitive::mo_algorithm;
/// let (a, lr) = ([1, 2, 3], [(0, 1), (0, 2), (1, 3)]);
/// let (mut ans, mut acc) = (0, 0);
/// mo_algorithm!(
///     &lr,
///     (l, r),
///     |i| acc -= a[i],
///     |i| acc += a[i],
///     |i| acc += a[i],
///     |i| acc -= a[i],
///     |i| ans += acc
/// );
/// assert_eq!(ans, 9);
/// ```
#[macro_export]
macro_rules! mo_algorithm {
    (
        $lr:expr,
        ($l:ident, $r:ident),
        |$i:tt| $inc:expr,
        |$d:tt| $dec:expr,
        |$a:tt| $answer:expr $(,)?
    ) => {{
        $crate::mo_algorithm!(
            $lr,
            ($l, $r),
            |$i| $inc,
            |$d| $dec,
            |$d| $dec,
            |$i| $inc,
            |$a| $answer
        );
    }};
    (
        $lr:expr,
        ($l:ident, $r:ident),
        |$il:tt| $incl:expr,
        |$dl:tt| $decl:expr,
        |$ir:tt| $incr:expr,
        |$dr:tt| $decr:expr,
        |$a:tt| $answer:expr $(,)?
    ) => {{
        fn mo_order<const SHIFTED: bool>(
            lr: &[(usize, usize)],
            maxv: usize,
            width: usize,
        ) -> (usize, Vec<usize>) {
            let shift = usize::from(SHIFTED) * (width / 2);
            let bucket = |x: usize| (x + shift) / width;
            let buckets = bucket(maxv) + 1;
            let mut pos = vec![0usize; buckets + 1];
            for &(l, _) in lr {
                pos[bucket(l) + 1] += 1;
            }
            for i in 1..=buckets {
                pos[i] += pos[i - 1];
            }
            let mut idx = vec![0usize; lr.len()];
            for (i, &(l, _)) in lr.iter().enumerate() {
                let p = &mut pos[bucket(l)];
                idx[*p] = i;
                *p += 1;
            }
            idx[..pos[0]].sort_unstable_by_key(|&i| lr[i].1);
            for b in (2..buckets).step_by(2) {
                idx[pos[b - 1]..pos[b]].sort_unstable_by_key(|&i| lr[i].1);
            }
            for b in (1..buckets).step_by(2) {
                idx[pos[b - 1]..pos[b]].sort_unstable_by_key(|&i| ::std::cmp::Reverse(lr[i].1));
            }
            let (mut l, mut r, mut len) = (0usize, 0usize, 0usize);
            for &i in &idx {
                let (nl, nr) = lr[i];
                len += l.abs_diff(nl) + r.abs_diff(nr);
                l = nl;
                r = nr;
            }
            (len, idx)
        }
        let lr: &[(usize, usize)] = $lr;
        let maxv = lr.iter().map(|&(l, r)| l.max(r)).max().unwrap_or_default();
        let width = ((maxv as f64) / (lr.len().max(1) as f64).sqrt())
            .round()
            .max(1.0) as usize;
        let (len0, idx0) = mo_order::<false>(lr, maxv, width);
        let (len1, idx1) = mo_order::<true>(lr, maxv, width);
        let idx = if len0 <= len1 { idx0 } else { idx1 };
        let (mut $l, mut $r) = (0usize, 0usize);
        for &$a in &idx {
            let (nl, nr) = lr[$a];
            $crate::mo_algorithm!(@move ($l, $r), (nl, nr),
                |$il| $incl, |$dl| $decl, |$ir| $incr, |$dr| $decr);
            $answer;
        }
    }};
    (rollback; $lr:expr,
        |$dl:tt| $decl:expr, |$ir:tt| $incr:expr,
        $reset:expr, $save:expr, |$s:tt, $rg:tt| $restore:expr, |$a:tt| $answer:expr $(,)?
    ) => {{
        let lr: &[(usize, usize)] = $lr;
        let n = lr.iter().map(|&(_, r)| r).max().unwrap_or_default();
        let width = ((n as f64 / (lr.len().max(1) as f64).sqrt()).round() as usize).max(1);
        let mut pos = vec![0usize; n / width + 1];
        for &(l, _) in lr {
            pos[l / width] += 1;
        }
        let mut sum = 0;
        for count in &mut pos {
            let k = *count;
            *count = sum;
            sum += k;
        }
        let mut order = vec![(0usize, 0usize); lr.len()];
        for (i, &(l, r)) in lr.iter().enumerate() {
            let p = &mut pos[l / width];
            order[*p] = (r, i);
            *p += 1;
        }
        let mut start = 0;
        for end in pos {
            let block = &mut order[start..end];
            start = end;
            block.sort_unstable_by_key(|p| p.0);
            let Some(base) = block.iter().map(|&(_, i)| lr[i].0).max() else { continue };
            $reset;
            let mut r = base;
            for &(right, $a) in block.iter() {
                let left = lr[$a].0;
                if r < right {
                    let $ir = r..right;
                    $incr;
                    r = right;
                }
                let saved = $save;
                // Queries ending before the pivot see an empty permanent suffix.
                let temporary = left..base.min(right);
                let $dl = temporary.clone();
                $decl;
                $answer;
                let $s = saved;
                let $rg = temporary;
                $restore;
            }
        }
    }};
    (updates; $lrt:expr, ($l:ident, $r:ident, $t:ident),
        |$il:tt| $incl:expr, |$dl:tt| $decl:expr, |$ir:tt| $incr:expr, |$dr:tt| $decr:expr,
        |$it:tt| $apply:expr, |$dt:tt| $undo:expr, |$a:tt| $answer:expr $(,)?
    ) => {{
        let lrt: &[(usize, usize, usize)] = $lrt;
        let n = lrt.iter().map(|&(_, r, _)| r).max().unwrap_or_default();
        let time = lrt.iter().map(|&(_, _, t)| t).max().unwrap_or_default();
        let q = lrt.len().max(1);
        // A time step touches both the update log and a noncontiguous array element.
        let scale = (n as f64 * n as f64 * time as f64 / q as f64).cbrt();
        let width = ((2.75 * scale).max(n as f64 / (q as f64).sqrt()) as usize).max(1);
        let cols = n / width + 1;
        let step = (width / 16).max(time.div_ceil((q / cols).max(1))).max(1);
        let mut blocks = vec![Vec::new(); cols * (time / step + 1)];
        for (i, &(l, r, t)) in lrt.iter().enumerate() {
            let (x, z) = (l / width, t / step);
            let x = if z % 2 == 0 { x } else { cols - 1 - x };
            blocks[z * cols + x].push((r, i));
        }
        let mut order = Vec::with_capacity(lrt.len());
        for (i, block) in blocks.iter_mut().enumerate() {
            block.sort_unstable();
            if i & 1 == 1 {
                block.reverse();
            }
            order.extend(block.iter().map(|&(_, j)| j));
        }
        let distance = |a: usize, b: usize| {
            let (x, y, t) = lrt[a];
            let (u, v, w) = lrt[b];
            x.abs_diff(u) + y.abs_diff(v) + 12 * t.abs_diff(w)
        };
        for i in 0..order.len().saturating_sub(3) {
            let (a, b, c, d) = (order[i], order[i + 1], order[i + 2], order[i + 3]);
            if distance(a, c) + distance(b, d) < distance(a, b) + distance(c, d) {
                order.swap(i + 1, i + 2);
            }
        }
        let (mut $l, mut $r, mut $t) = (0usize, 0usize, 0usize);
        for $a in order {
            let (nl, nr, nt) = lrt[$a];
            $crate::mo_algorithm!(@move ($l, $r), (nl, nr),
                |$il| $incl, |$dl| $decl, |$ir| $incr, |$dr| $decr);
            while $t < nt {
                let $it = $t;
                $apply;
                $t += 1;
            }
            while $t > nt {
                $t -= 1;
                let $dt = $t;
                $undo;
            }
            $answer;
        }
    }};
    (@move ($l:ident, $r:ident), ($nl:ident, $nr:ident),
        |$il:tt| $incl:expr, |$dl:tt| $decl:expr, |$ir:tt| $incr:expr, |$dr:tt| $decr:expr
    ) => {{
        while $l > $nl {
            $l -= 1;
            let $dl: usize = $l;
            $decl;
        }
        while $r < $nr {
            let $ir: usize = $r;
            $incr;
            $r += 1;
        }
        while $l < $nl {
            let $il: usize = $l;
            $incl;
            $l += 1;
        }
        while $r > $nr {
            $r -= 1;
            let $dr: usize = $r;
            $decr;
        }
    }};
}

#[cfg(test)]
mod tests {
    use crate::{rand, tools::NotEmptySegment as Nes, tools::Xorshift};

    #[test]
    fn test_mo_algorithm() {
        let mut rng = Xorshift::default();
        for _ in 0..50 {
            rand!(rng, n: 1..50, q: 1..100, a: [1i64..1000; n], lr: [Nes(n); q]);
            let mut ans = 0;
            let mut acc = 0;
            mo_algorithm!(
                &lr,
                (l, r),
                |i| acc -= a[i],
                |i| acc += a[i],
                |i| acc += a[i],
                |i| acc -= a[i],
                |i| ans += acc
            );
            let mut exp = 0;
            for (l, r) in lr {
                exp += a[l..r].iter().sum::<i64>();
            }
            assert_eq!(ans, exp);
        }
    }

    #[test]
    fn rollback() {
        use std::collections::VecDeque;

        for n in 0..=96 {
            let ranges: Vec<_> = (0..=n).flat_map(|l| (l..=n).map(move |r| (l, r))).collect();
            let sparse: Vec<_> = (0..=n).map(|l| (l, n)).collect();
            for ranges in [&ranges[..0], &ranges[..1], &sparse, &ranges] {
                let q = ranges.len();
                let mut deque = VecDeque::new();
                let mut seen = vec![false; q];
                mo_algorithm!(rollback; ranges,
                    |range| {
                        for i in range.rev() {
                            deque.push_front(i);
                        }
                    },
                    |range| deque.extend(range),
                    deque.clear(), deque.len(),
                    |size, range| {
                        assert!(deque.drain(..range.len()).eq(range));
                        assert_eq!(deque.len(), size);
                    },
                    |i| {
                        let (l, r) = ranges[i];
                        assert!(deque.iter().copied().eq(l..r));
                        assert!(!std::mem::replace(&mut seen[i], true));
                    }
                );
                assert!(seen.into_iter().all(|x| x));
            }
        }
    }

    #[test]
    fn updates() {
        use std::collections::VecDeque;

        let mut rng = Xorshift::default();
        for n in 0..=128 {
            let mut versions = vec![vec![0; n]];
            let mut changes = vec![];
            for i in 0..n * 2 {
                let p = if i % 3 == 0 { n - 1 } else { rng.random(0..n) };
                let mut a = versions.last().unwrap().clone();
                changes.push((p, a[p], i + 1));
                a[p] = i + 1;
                versions.push(a);
            }
            let mut queries = vec![(0, n, 0), (0, n, changes.len()), (n, n, 0)];
            for _ in 0..n * 16 {
                let l = rng.random(0..=n);
                queries.push((l, rng.random(l..=n), rng.random(0..versions.len())));
            }
            let mut a = versions[0].clone();
            let mut deque = VecDeque::new();
            let mut seen = vec![false; queries.len()];
            mo_algorithm!(updates; &queries, (l, r, t),
                |i| assert_eq!(deque.pop_front(), Some(a[i])),
                |i| deque.push_front(a[i]),
                |i| deque.push_back(a[i]),
                |i| assert_eq!(deque.pop_back(), Some(a[i])),
                |j| {
                    let (p, before, after) = changes[j];
                    assert_eq!(a[p], before);
                    a[p] = after;
                    if (l..r).contains(&p) { deque[p - l] = after; }
                },
                |j| {
                    let (p, before, after) = changes[j];
                    assert_eq!(a[p], after);
                    a[p] = before;
                    if (l..r).contains(&p) { deque[p - l] = before; }
                },
                |i| {
                    assert_eq!((l, r, t), queries[i]);
                    assert_eq!(deque, &versions[t][l..r]);
                    assert!(!std::mem::replace(&mut seen[i], true));
                }
            );
            assert!(seen.into_iter().all(|x| x));
        }
    }
}
