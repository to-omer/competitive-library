use super::{DirectedSparseGraph, prefetch_block};

/// Strongly connected components in topological order.
#[codesnip::entry("StronglyConnectedComponent", include("avx_helper"))]
#[derive(Debug, Clone)]
pub struct StronglyConnectedComponent {
    vertices: Vec<u32>,
    // Vertices before starts[0] and from starts.last() on are singleton components.
    starts: Vec<u32>,
}

#[codesnip::entry("StronglyConnectedComponent")]
impl StronglyConnectedComponent {
    /// Decomposes a directed graph on `0..n` in O(V + E) time and space.
    pub fn from_edges(n: usize, edges: impl Iterator<Item = (usize, usize)>) -> Self {
        // Vertices without outgoing edges are never queued and come last. The slack takes
        // the writes past the queued vertices.
        let mut vertices = vec![0u32; n + 8];
        let mut m = 0;
        let mut counts = vec![0u8; n];
        let (mut rows, overflow) = link_edges(
            n,
            edges.inspect(|&(_, v)| {
                counts[v] = counts[v].saturating_add(1);
                m += 1;
            }),
        );
        // Byte in-degrees. Unless one is large, Kahn's algorithm keeps the in-degree minus
        // one, so the decrement that empties a count borrows. Otherwise counts saturate at
        // 255, which marks a vertex that is never queued.
        let saturated = counts.iter().fold(0, |x, &c| x.max(c)) > 253;
        let mut has_out = vec![0u64; n.div_ceil(64)];
        let mut tail = if saturated {
            scan::<true>(&rows, &mut counts, &mut has_out, &mut vertices)
        } else {
            scan::<false>(&rows, &mut counts, &mut has_out, &mut vertices)
        };
        let sink_pos: usize = has_out.iter().map(|w| w.count_ones() as usize).sum();
        if tail == 0 && sink_pos == n && m == n {
            return decompose_permutation(rows);
        }
        tail = if saturated {
            kahn::<true>(&rows, &overflow, &mut counts, &mut vertices, tail, sink_pos)
        } else {
            kahn::<false>(&rows, &overflow, &mut counts, &mut vertices, tail, sink_pos)
        };
        write_sinks(&has_out, n, &mut vertices[sink_pos..]);
        vertices.truncate(n);
        let mut starts = Vec::new();
        if tail < sink_pos {
            if saturated {
                for &v in &vertices[..tail] {
                    counts[v as usize] = 0;
                }
            }
            keep_rest(&counts, saturated, &mut has_out);
            let roots = (0..)
                .zip(&has_out)
                .flat_map(|(w, &word)| bits(w * 64, word));
            let out = &mut vertices[tail..sink_pos];
            decompose(&mut rows, &overflow, roots, out, tail, &mut starts);
            starts.reverse();
        }
        starts.push(sink_pos as u32);
        Self { vertices, starts }
    }

    pub fn size(&self) -> usize {
        let post = self.vertices.len() - *self.starts.last().unwrap() as usize;
        self.starts[0] as usize + self.starts.len() - 1 + post
    }

    /// Returns the vertex slices in topological order. The order within each slice is unspecified.
    pub fn components(&self) -> impl DoubleEndedIterator<Item = &[u32]> {
        let pre = &self.vertices[..self.starts[0] as usize];
        let groups = self
            .starts
            .windows(2)
            .map(|r| &self.vertices[r[0] as usize..r[1] as usize]);
        let post = &self.vertices[*self.starts.last().unwrap() as usize..];
        pre.iter()
            .map(std::slice::from_ref)
            .chain(groups)
            .chain(post.iter().map(std::slice::from_ref))
    }

    /// Maps each vertex to its zero-based component index in topological order.
    pub fn component_ids(&self) -> Vec<usize> {
        let mut ids = vec![0; self.vertices.len()];
        for (id, group) in self.components().enumerate() {
            for &v in group {
                ids[v as usize] = id;
            }
        }
        ids
    }

    /// Returns whether a component contains more than one vertex.
    pub fn has_loop(&self) -> bool {
        self.vertices.len() != self.size()
    }
}

#[codesnip::entry(when("StronglyConnectedComponent", "SparseGraph"))]
impl StronglyConnectedComponent {
    /// Builds the condensation graph from the original directed edges.
    pub fn gen_cgraph(
        &self,
        edges: impl IntoIterator<Item = (usize, usize)>,
    ) -> DirectedSparseGraph {
        let ids = self.component_ids();
        let mut used = std::collections::HashSet::new();
        let edges = edges
            .into_iter()
            .filter_map(|(u, v)| {
                let u = ids[u];
                let v = ids[v];
                (u != v && used.insert((u, v))).then_some((u, v))
            })
            .collect();
        DirectedSparseGraph::from_edges(self.size(), edges)
    }
}

/// Links `edges` (targets in `0..n`) into one record per vertex: `first | rest << 32` with
/// one-based targets. `first` is 0 without edges; `rest` is 0, a second target, or
/// `n + 1 + i` for `overflow[i]`, a record in the same format whose `rest` is never 0.
#[codesnip::entry("StronglyConnectedComponent")]
fn link_edges(n: usize, edges: impl Iterator<Item = (usize, usize)>) -> (Vec<u64>, Vec<u64>) {
    let mut rows = vec![0u64; n];
    let mut overflow: Vec<u64> = Vec::with_capacity(edges.size_hint().0);
    let mut spills = 0;
    for (u, v) in edges {
        assert!(v < n);
        let row = rows[u];
        if spills == overflow.capacity() {
            // SAFETY: `overflow[..spills]` is initialized.
            unsafe { overflow.set_len(spills) };
            overflow.reserve(1);
        }
        // SAFETY: `spills` is below the capacity. The record is kept only on a spill.
        unsafe { overflow.as_mut_ptr().add(spills).write(row) };
        let spill = row >> 32 != 0;
        let rest = if spill {
            (n + 1 + spills) as u64
        } else {
            row & 0xffff_ffff
        };
        spills += usize::from(spill);
        rows[u] = (v as u64 + 1) | rest << 32;
    }
    // SAFETY: as above.
    unsafe { overflow.set_len(spills) };
    (rows, overflow)
}

#[codesnip::entry("StronglyConnectedComponent")]
fn bits(base: usize, mut word: u64) -> impl Iterator<Item = u32> {
    std::iter::from_fn(move || {
        let i = word.trailing_zeros();
        word &= word.wrapping_sub(1);
        (i < 64).then_some(base as u32 + i)
    })
}

/// Sets `has_out` from `rows`, queues the vertices with outgoing edges and count 0, and
/// prepares the counts for Kahn's algorithm. Returns the queue length.
#[codesnip::entry("StronglyConnectedComponent")]
fn scan<const SATURATED: bool>(
    rows: &[u64],
    counts: &mut [u8],
    has_out: &mut [u64],
    queue: &mut [u32],
) -> usize {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 is available.
        return unsafe { scan_avx2::<SATURATED>(rows, counts, has_out, queue) };
    }
    let mut tail = 0;
    for (v, (&row, count)) in rows.iter().zip(counts).enumerate() {
        let has = row != 0;
        has_out[v / 64] |= u64::from(has) << (v % 64);
        queue[tail] = v as u32;
        tail += usize::from(has && *count == 0);
        *count = match (SATURATED, has) {
            (false, true) => count.wrapping_sub(1),
            (false, false) => *count + 1,
            (true, true) => *count,
            (true, false) => 255,
        };
    }
    tail
}

#[codesnip::entry("StronglyConnectedComponent")]
fn kahn<const SATURATED: bool>(
    rows: &[u64],
    overflow: &[u64],
    counts: &mut [u8],
    queue: &mut [u32],
    mut tail: usize,
    sink_pos: usize,
) -> usize {
    assert!(sink_pos < queue.len() && counts.len() == rows.len());
    let n = rows.len() as u32;
    let rows = rows.as_ptr();
    let counts = counts.as_mut_ptr();
    let queue = queue.as_mut_ptr();
    let mut head = 0;
    // SAFETY: records hold targets below `n` and valid overflow indices, the queue holds
    // vertices, and `tail` stays at most `sink_pos`.
    unsafe {
        let push = |t: u32, tail: usize| {
            let count = counts.add(t as usize);
            let queued = if SATURATED {
                let c = *count;
                *count = c.wrapping_sub(u8::from(c != 255));
                c == 1
            } else {
                let (c, borrow) = (*count).overflowing_sub(1);
                *count = c;
                borrow
            };
            queue.add(tail).write(t);
            tail + usize::from(queued)
        };
        while head < tail && tail < sink_pos {
            if head + 32 < tail {
                prefetch_block(&*rows.add(*queue.add(head + 32) as usize));
            }
            let u = *queue.add(head);
            head += 1;
            let row = *rows.add(u as usize);
            tail = push(row as u32 - 1, tail);
            let mut rest = (row >> 32) as u32;
            while rest > n {
                let record = *overflow.as_ptr().add((rest - n - 1) as usize);
                tail = push(record as u32 - 1, tail);
                rest = (record >> 32) as u32;
            }
            // Without a second target, the decrement falls on `u`, which is already queued.
            tail = push(if rest != 0 { rest - 1 } else { u }, tail);
        }
    }
    tail
}

#[codesnip::entry("StronglyConnectedComponent")]
fn write_sinks(has_out: &[u64], n: usize, out: &mut [u32]) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 is available.
        return unsafe { write_sinks_avx2(has_out, n, out) };
    }
    let mut len = 0;
    for (w, &word) in has_out.iter().enumerate() {
        for v in bits(w * 64, !word).take_while(|&v| (v as usize) < n) {
            out[len] = v;
            len += 1;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[codesnip::entry("StronglyConnectedComponent")]
#[target_feature(enable = "avx2")]
fn write_sinks_avx2(has_out: &[u64], n: usize, out: &mut [u32]) {
    let mut len = 0;
    for (w, &word) in has_out.iter().enumerate() {
        let mask = if w * 64 + 64 > n {
            (1 << (n % 64)) - 1
        } else {
            !0
        };
        len = compress_avx2(out, len, w * 64, !word & mask);
    }
}

/// Keeps in `has_out` only the vertices left by Kahn's algorithm.
#[codesnip::entry("StronglyConnectedComponent")]
fn keep_rest(counts: &[u8], saturated: bool, has_out: &mut [u64]) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // SAFETY: AVX2 is available.
        return unsafe { keep_rest_avx2(counts, saturated, has_out) };
    }
    for (word, counts) in has_out.iter_mut().zip(counts.chunks(64)) {
        let mut mask = 0;
        for (k, &c) in counts.iter().enumerate() {
            mask |= u64::from(if saturated { c != 0 } else { c < 254 }) << k;
        }
        *word &= mask;
    }
}

#[cfg(target_arch = "x86_64")]
#[codesnip::entry("StronglyConnectedComponent")]
#[target_feature(enable = "avx2")]
fn keep_rest_avx2(counts: &[u8], saturated: bool, has_out: &mut [u64]) {
    use std::arch::x86_64::*;
    let (counts32, counts_rest) = counts.as_chunks::<32>();
    for (i, counts) in counts32.iter().enumerate() {
        // SAFETY: `counts` holds 32 bytes.
        let c = unsafe { _mm256_loadu_si256(counts.as_ptr().cast()) };
        let mask = if saturated {
            !_mm256_movemask_epi8(_mm256_cmpeq_epi8(c, _mm256_setzero_si256()))
        } else {
            _mm256_movemask_epi8(_mm256_cmpeq_epi8(
                _mm256_min_epu8(c, _mm256_set1_epi8(-3)),
                c,
            ))
        };
        has_out[i / 2] &= !(u64::from(!(mask as u32)) << (32 * (i % 2)));
    }
    let base = counts32.len() * 32;
    for (k, &c) in (base..).zip(counts_rest) {
        if if saturated { c == 0 } else { c >= 254 } {
            has_out[k / 64] &= !(1 << (k % 64));
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[codesnip::entry("StronglyConnectedComponent")]
#[target_feature(enable = "avx2")]
#[inline]
fn compress_avx2(out: &mut [u32], mut len: usize, base: usize, mut mask: u64) -> usize {
    use std::arch::x86_64::*;
    // Byte b holds the positions of the set bits of b.
    const LANES: [u64; 256] = {
        let mut lanes = [0; 256];
        let mut b = 0;
        while b < 256 {
            let (mut k, mut i) = (0, 0);
            while i < 8 {
                if b >> i & 1 != 0 {
                    lanes[b] |= (i as u64) << (8 * k);
                    k += 1;
                }
                i += 1;
            }
            b += 1;
        }
        lanes
    };
    assert!(len + mask.count_ones() as usize + 8 <= out.len());
    let mut at = _mm256_set1_epi32(base as i32);
    for _ in 0..8 {
        let b = mask as u8;
        let lanes = _mm256_cvtepu8_epi32(_mm_cvtsi64_si128(LANES[b as usize] as i64));
        // SAFETY: the assertion leaves 8 slots past every write.
        unsafe {
            _mm256_storeu_si256(
                out.as_mut_ptr().add(len).cast(),
                _mm256_add_epi32(lanes, at),
            )
        };
        len += b.count_ones() as usize;
        mask >>= 8;
        at = _mm256_add_epi32(at, _mm256_set1_epi32(8));
    }
    len
}

#[cfg(target_arch = "x86_64")]
#[codesnip::entry("StronglyConnectedComponent")]
#[target_feature(enable = "avx2")]
fn scan_avx2<const SATURATED: bool>(
    rows: &[u64],
    counts: &mut [u8],
    has_out: &mut [u64],
    queue: &mut [u32],
) -> usize {
    use std::arch::x86_64::*;
    let mut tail = 0;
    let (rows64, rows_rest) = rows.as_chunks::<64>();
    let (counts64, counts_rest) = counts.as_chunks_mut::<64>();
    for (w, (rows, counts)) in rows64.iter().zip(counts64).enumerate() {
        let mut word = 0;
        for (k, rows) in rows.as_chunks::<4>().0.iter().enumerate() {
            // SAFETY: `rows` holds 32 bytes.
            let r = unsafe { _mm256_loadu_si256(rows.as_ptr().cast()) };
            let empty = _mm256_castsi256_pd(_mm256_cmpeq_epi64(r, _mm256_setzero_si256()));
            word |= u64::from(_mm256_movemask_pd(empty) as u8 ^ 0xf) << (4 * k);
        }
        has_out[w] = word;
        let mut sources = 0;
        for (half, counts) in counts.as_chunks_mut::<32>().0.iter_mut().enumerate() {
            let bits = (word >> (32 * half)) as u32;
            // Byte i is all ones where bit i of `bits` is set.
            let has = _mm256_cmpeq_epi8(
                _mm256_and_si256(
                    _mm256_shuffle_epi8(
                        _mm256_set1_epi32(bits as i32),
                        _mm256_setr_epi64x(
                            0,
                            0x0101_0101_0101_0101,
                            0x0202_0202_0202_0202,
                            0x0303_0303_0303_0303,
                        ),
                    ),
                    _mm256_set1_epi64x(0x8040_2010_0804_0201u64 as i64),
                ),
                _mm256_set1_epi64x(0x8040_2010_0804_0201u64 as i64),
            );
            // SAFETY: `counts` holds 32 bytes.
            let c = unsafe { _mm256_loadu_si256(counts.as_ptr().cast()) };
            let zero = _mm256_movemask_epi8(_mm256_cmpeq_epi8(c, _mm256_setzero_si256())) as u32;
            sources |= u64::from(zero & bits) << (32 * half);
            let c = if SATURATED {
                _mm256_or_si256(c, _mm256_andnot_si256(has, _mm256_set1_epi8(-1)))
            } else {
                _mm256_add_epi8(c, _mm256_or_si256(has, _mm256_set1_epi8(1)))
            };
            // SAFETY: as above.
            unsafe { _mm256_storeu_si256(counts.as_mut_ptr().cast(), c) };
        }
        tail = compress_avx2(queue, tail, w * 64, sources);
    }
    let base = rows64.len() * 64;
    for (k, (&row, count)) in rows_rest.iter().zip(counts_rest).enumerate() {
        let has = row != 0;
        has_out[base / 64] |= u64::from(has) << k;
        queue[tail] = (base + k) as u32;
        tail += usize::from(has && *count == 0);
        *count = match (SATURATED, has) {
            (false, true) => count.wrapping_sub(1),
            (false, false) => *count + 1,
            (true, true) => *count,
            (true, false) => 255,
        };
    }
    tail
}

/// Path-based search from `roots` over records in the format of [`link_edges`]. Rows of 0
/// and `u64::MAX` are finished vertices. Each component found is moved to the end of the
/// unused part of `out`, and its start plus `base` is pushed to `starts`.
#[codesnip::entry("StronglyConnectedComponent")]
fn decompose(
    rows: &mut [u64],
    overflow: &[u64],
    roots: impl Iterator<Item = u32>,
    out: &mut [u32],
    base: usize,
    starts: &mut Vec<u32>,
) {
    // An open vertex holds `OPEN | (its position in out + 1)`.
    const OPEN: u32 = 1 << 31;
    let n = rows.len() as u32;
    let rows = rows.as_mut_ptr();
    let mut stack = Vec::new();
    // Open vertices with unexamined edges: their rank and the rest of their edges.
    let mut branches: Vec<(u32, u32)> = Vec::new();
    let mut open = 0;
    let mut end = out.len();
    for root in roots {
        assert!(root < n);
        // SAFETY: records hold targets below `n` and valid overflow indices.
        unsafe {
            if (*rows.add(root as usize) as u32).wrapping_sub(1) >= OPEN - 1 {
                continue;
            }
            let mut v = root;
            loop {
                let row = *rows.add(v as usize);
                let first = row as u32;
                if first.wrapping_sub(1) < OPEN - 1 {
                    out[open] = v;
                    stack.push(open as u32);
                    open += 1;
                    *rows.add(v as usize) = u64::from(OPEN | open as u32);
                    let rest = (row >> 32) as u32;
                    if rest != 0 {
                        branches.push((open as u32, rest));
                    }
                    v = first - 1;
                    continue;
                }
                if first > OPEN && first != u32::MAX {
                    let rank = first & !OPEN;
                    while stack.last().is_some_and(|&i| i >= rank) {
                        stack.pop();
                    }
                }
                // Open vertices deeper than the last branch have no edges left to examine.
                let parent = branches.last().map_or(0, |&(rank, _)| rank);
                while let Some(&first) = stack.last()
                    && first >= parent
                {
                    stack.pop();
                    let first = first as usize;
                    end -= open - first;
                    for i in (0..open - first).rev() {
                        let u = out[first + i];
                        *rows.add(u as usize) = u64::MAX;
                        out[end + i] = u;
                    }
                    open = first;
                    starts.push((base + end) as u32);
                }
                let Some((_, rest)) = branches.last_mut() else {
                    break;
                };
                if *rest <= n {
                    v = *rest - 1;
                    branches.pop();
                } else {
                    let record = *overflow.as_ptr().add((*rest - n - 1) as usize);
                    v = record as u32 - 1;
                    *rest = (record >> 32) as u32;
                }
            }
        }
    }
}

/// Splits a graph whose vertices all have in- and out-degree one into its cycles. Walkers
/// claim vertices in turn so that their cache misses overlap; a walker that reaches a claimed
/// vertex unites its walk with the owner's.
#[codesnip::entry("StronglyConnectedComponent")]
fn decompose_permutation(mut rows: Vec<u64>) -> StronglyConnectedComponent {
    const WALKERS: usize = 16;
    const CLAIMED: u64 = 1 << 63;
    let n = rows.len();
    let mut parent: Vec<u32> = Vec::new();
    let mut scan = 0;
    let mut start = |rows: &mut [u64], parent: &mut Vec<u32>| {
        while scan < n && rows[scan] >= CLAIMED {
            scan += 1;
        }
        let v = *rows.get(scan)?;
        let id = parent.len() as u32;
        parent.push(id);
        rows[scan] = CLAIMED | u64::from(id);
        let next = v as u32 - 1;
        prefetch_block(&rows[next as usize]);
        Some((next, id))
    };
    let find = |parent: &mut [u32], mut x: u32| {
        while parent[x as usize] != x {
            let grand = parent[parent[x as usize] as usize];
            parent[x as usize] = grand;
            x = grand;
        }
        x
    };
    let mut walkers: Vec<(u32, u32)> = std::iter::from_fn(|| start(&mut rows, &mut parent))
        .take(WALKERS)
        .collect();
    while !walkers.is_empty() {
        let mut j = 0;
        while j < walkers.len() {
            let (v, id) = walkers[j];
            let row = rows[v as usize];
            if row < CLAIMED {
                rows[v as usize] = CLAIMED | u64::from(id);
                let next = row as u32 - 1;
                prefetch_block(&rows[next as usize]);
                walkers[j].0 = next;
                j += 1;
                continue;
            }
            let a = find(&mut parent, id);
            let b = find(&mut parent, row as u32);
            parent[a as usize] = b;
            if let Some(walker) = start(&mut rows, &mut parent) {
                walkers[j] = walker;
                j += 1;
            } else {
                walkers.swap_remove(j);
            }
        }
    }
    // Number the cycles at their roots (marked by the top bit), label every walk with its
    // cycle, and sort the vertices by cycle.
    const ROOT: u32 = 1 << 31;
    let mut cycles = 0;
    for (x, p) in (0..).zip(&mut parent) {
        if *p == x {
            *p = ROOT | cycles;
            cycles += 1;
        }
    }
    for x in 0..parent.len() {
        let mut root = x;
        while parent[root] & ROOT == 0 {
            root = parent[root] as usize;
        }
        parent[x] = parent[root];
    }
    let mut starts = vec![0u32; cycles as usize + 1];
    for row in &mut rows {
        *row = u64::from(parent[*row as u32 as usize] & !ROOT);
        starts[*row as usize] += 1;
    }
    for i in 1..cycles as usize {
        starts[i] += starts[i - 1];
    }
    starts[cycles as usize] = n as u32;
    let mut vertices = vec![0; n];
    for (v, &row) in rows.iter().enumerate().rev() {
        let start = &mut starts[row as usize];
        *start -= 1;
        vertices[*start as usize] = v as u32;
    }
    StronglyConnectedComponent { vertices, starts }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{integer_cases, sequence_cases},
    };

    fn check(n: usize, edges: &[(usize, usize)]) {
        let words = n.div_ceil(64);
        let mut reachable = vec![0u64; n * words];
        for v in 0..n {
            reachable[v * words + v / 64] |= 1 << (v % 64);
        }
        for &(u, v) in edges {
            reachable[u * words + v / 64] |= 1 << (v % 64);
        }
        for k in 0..n {
            let destinations = reachable[k * words..][..words].to_vec();
            for row in reachable.chunks_mut(words) {
                if row[k / 64] >> (k % 64) & 1 != 0 {
                    row.iter_mut().zip(&destinations).for_each(|(r, d)| *r |= d);
                }
            }
        }
        let reaches = |u: usize, v: usize| reachable[u * words + v / 64] >> (v % 64) & 1 != 0;
        // A size hint of 0 makes the records grow from an empty buffer.
        let scc = if edges.len().is_multiple_of(2) {
            StronglyConnectedComponent::from_edges(n, edges.iter().copied())
        } else {
            StronglyConnectedComponent::from_edges(n, edges.iter().copied().filter(|_| true))
        };
        let mut ids = vec![usize::MAX; n];
        for (id, group) in scc.components().enumerate() {
            assert!(!group.is_empty());
            for &v in group {
                assert_eq!(std::mem::replace(&mut ids[v as usize], id), usize::MAX);
            }
        }
        assert!(!ids.contains(&usize::MAX));
        assert_eq!(ids, scc.component_ids());
        assert_eq!(scc.size(), scc.components().count());
        assert!(
            scc.components()
                .rev()
                .eq(scc.components().collect::<Vec<_>>().into_iter().rev())
        );
        assert_eq!(
            scc.has_loop(),
            scc.components().any(|group| group.len() > 1)
        );
        for u in 0..n {
            for v in 0..n {
                if reaches(u, v) {
                    if reaches(v, u) {
                        assert_eq!(ids[u], ids[v]);
                    } else {
                        assert!(ids[u] < ids[v]);
                    }
                } else {
                    assert_ne!(ids[u], ids[v]);
                }
            }
        }
        let mut expected: Vec<_> = edges
            .iter()
            .map(|&(u, v)| (ids[u], ids[v]))
            .filter(|&(u, v)| u != v)
            .collect();
        expected.sort_unstable();
        expected.dedup();
        let mut graph = scc.gen_cgraph(edges.iter().copied());
        assert_eq!(graph.vertices_size(), scc.size());
        graph.edges.sort_unstable();
        assert_eq!(graph.edges, expected);
    }

    #[test]
    fn components() {
        for n in 0..=4 {
            for mask in 0..1u32 << (n * n) {
                let edges: Vec<_> = (0..n * n)
                    .filter(|&i| mask >> i & 1 != 0)
                    .map(|i| (i / n, i % n))
                    .collect();
                check(n, &edges);
            }
        }
        let mut rng = Xorshift::default();
        for n in integer_cases(1usize..=64) {
            for pairs in sequence_cases(&mut rng, 0..=n * n - 1, 0..=n * n) {
                let edges: Vec<_> = pairs.into_iter().map(|i| (i / n, i % n)).collect();
                check(n, &edges);
            }
        }
        for n in [65, 127, 128, 129, 300, 640] {
            for m in [n / 2, n, 2 * n, 4 * n] {
                let edges: Vec<_> = (0..m)
                    .map(|_| (rng.random(0..n), rng.random(0..n)))
                    .collect();
                check(n, &edges);
            }
            // Cycles: one, merged by several walkers, of random lengths, and self-loops.
            let mut perm: Vec<usize> = (0..n).collect();
            for i in (1..n).rev() {
                perm.swap(i, rng.random(0..=i));
            }
            check(
                n,
                &(0..n)
                    .map(|i| (perm[i], perm[(i + 1) % n]))
                    .collect::<Vec<_>>(),
            );
            let mut cycles = Vec::new();
            let mut i = 0;
            while i < n {
                let len = rng.random(1..=(n - i).min(20));
                cycles.extend((0..len).map(|k| (perm[i + k], perm[i + (k + 1) % len])));
                i += len;
            }
            check(n, &cycles);
            check(n, &(0..n).map(|v| (v, v)).collect::<Vec<_>>());
            // A core of `k` cycle vertices fed by a DAG and leading to vertices with edges only
            // into sinks.
            for k in [1, n / 16, n / 2] {
                let mut edges: Vec<_> = (0..k).map(|i| (perm[i], perm[(i + 1) % k])).collect();
                for i in k..n {
                    let v = perm[i];
                    match rng.rand(3) {
                        0 => edges.push((v, perm[rng.random(0..i)])),
                        1 => edges.push((perm[rng.random(0..k)], v)),
                        _ => edges.push((perm[rng.random(0..i)], v)),
                    }
                }
                check(n, &edges);
            }
        }
        // In-degrees around the largest exact count, with the hub inside a cycle.
        for indeg in [252, 253, 254, 255, 256, 300] {
            let n = indeg + 4;
            let mut edges: Vec<_> = (1..=indeg).map(|u| (u, 0)).collect();
            edges.extend([(0, n - 3), (n - 3, n - 2), (n - 2, n - 3), (n - 2, n - 1)]);
            check(n, &edges);
            edges.push((n - 2, 0));
            check(n, &edges);
        }
    }
}
