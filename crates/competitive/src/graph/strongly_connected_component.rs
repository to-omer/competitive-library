use super::{DirectedEdgeListGraph, advise_huge_pages, prefetch_block};

/// Strongly connected components in topological order.
#[derive(Debug, Clone)]
pub struct StronglyConnectedComponent {
    vertices: Vec<u32>,
    // Vertices before starts[0] and from starts.last() on are singleton components.
    starts: Vec<u32>,
}

impl StronglyConnectedComponent {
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

impl DirectedEdgeListGraph {
    /// Decomposes the graph in O(V + E) time and space.
    pub fn strongly_connected_components(&self) -> StronglyConnectedComponent {
        let n = self.vertices_size();
        let m = self.edges_size();
        let threshold = if n <= 128 { 2 * n } else { 4 * n };
        if n < 64 || m >= threshold {
            return self.tarjan();
        }
        let mut rows = vec![0u64; n];
        let mut counts = vec![0u8; n];
        let mut overflow = Vec::with_capacity(m);
        let mut spills = 0;
        // One-based targets. The upper half holds the second target or a link above n.
        let ahead = if n < 32_768 {
            &[][..]
        } else {
            self.edges().as_slice()
        };
        for (i, &(u, v)) in self.edges().enumerate() {
            if let Some(&(a, b)) = ahead.get(i + 32) {
                prefetch_block(&rows[a]);
                prefetch_block(&counts[b]);
            }
            counts[v] = counts[v].saturating_add(1);
            let row = rows[u];
            overflow.spare_capacity_mut()[spills].write(row);
            let spill = row >> 32 != 0;
            let rest = if spill { (n + 1 + spills) as u64 } else { row };
            spills += usize::from(spill);
            rows[u] = (v as u64 + 1) | rest << 32;
        }
        // SAFETY: each increment follows a write at the old length.
        unsafe { overflow.set_len(spills) };
        // The slack takes the writes past the queued vertices.
        let mut vertices = vec![0u32; n + 8];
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
        StronglyConnectedComponent { vertices, starts }
    }

    /// Returns (edge index, surviving representative, absorbed representative)
    /// in insertion order. Initially every vertex represents itself.
    /// Processes all edge insertions offline in O(V + E log(E + 1)) time.
    pub fn incremental_scc(&self) -> Vec<(usize, usize, usize)> {
        let n = self.vertices_size();
        let m = self.edges_size();
        let mut offsets = vec![0u32; n + 1];
        for &(u, v) in self.edges() {
            if u != v {
                offsets[u] += 1;
            }
        }
        let mut sum = 0;
        for end in &mut offsets {
            sum += *end;
            *end = sum;
        }
        let mut edges = vec![(0, 0); sum as usize];
        for (i, &(u, v)) in self.edges().enumerate().rev() {
            if u != v {
                offsets[u] -= 1;
                edges[offsets[u] as usize] = (v as u32, i as u32);
            }
        }
        let mut events = Vec::with_capacity(n.min(m));
        if !edges.is_empty() {
            let graph = TimedGraph {
                offsets,
                edges,
                vertices: (0..n as u32).collect(),
            };
            graph.split(0, m as u32 - 1, true, &mut events);
            events.sort_unstable_by_key(|e| e.0);
        }
        events
    }

    fn tarjan(&self) -> StronglyConnectedComponent {
        let n = self.vertices_size();
        let mut offsets = vec![0u32; n + 1];
        for &(u, _) in self.edges() {
            offsets[u] += 1;
        }
        let mut sum = 0;
        for offset in &mut offsets {
            sum += *offset;
            *offset = sum;
        }
        let mut targets = vec![0u32; self.edges_size()];
        advise_huge_pages(&mut targets);
        for (i, &(u, v)) in self.edges().enumerate() {
            if let Some(&(p, _)) = self.edges().as_slice().get(i + 32) {
                prefetch_block(&targets[offsets[p] as usize - 1]);
            }
            offsets[u] -= 1;
            targets[offsets[u] as usize] = v as u32;
        }
        tarjan(n, |v| {
            targets[offsets[v] as usize..offsets[v + 1] as usize]
                .iter()
                .copied()
        })
    }
}

fn bits(base: usize, mut word: u64) -> impl Iterator<Item = u32> {
    std::iter::from_fn(move || {
        let i = word.trailing_zeros();
        word &= word.wrapping_sub(1);
        (i < 64).then_some(base as u32 + i)
    })
}

/// Sets `has_out` from `rows`, queues the vertices with outgoing edges and count 0, and
/// prepares the counts for Kahn's algorithm. Returns the queue length.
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

/// Path-based search from `roots` over packed adjacency lists. Rows of 0
/// and `u64::MAX` are finished vertices. Each component found is moved to the end of the
/// unused part of `out`, and its start plus `base` is pushed to `starts`.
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
/// claim vertices in turn so that their cache misses overlap. As every vertex has one
/// predecessor, a walk ends at the first vertex of a walk, so the walks it runs into form
/// one cycle of walks per cycle of the graph.
fn decompose_permutation(mut rows: Vec<u64>) -> StronglyConnectedComponent {
    const WALKERS: usize = 16;
    const CLAIMED: u64 = 1 << 63;
    let n = rows.len();
    // The walk that each walk runs into.
    let mut runs_into: Vec<u32> = Vec::new();
    let mut scan = 0;
    let mut start = |rows: &mut [u64], runs_into: &mut Vec<u32>| {
        while scan < n && rows[scan] >= CLAIMED {
            scan += 1;
        }
        let v = *rows.get(scan)?;
        let id = runs_into.len() as u32;
        runs_into.push(id);
        rows[scan] = CLAIMED | u64::from(id);
        let next = v as u32 - 1;
        prefetch_block(&rows[next as usize]);
        Some((next, id))
    };
    let mut walkers: Vec<(u32, u32)> = std::iter::from_fn(|| start(&mut rows, &mut runs_into))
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
            runs_into[id as usize] = row as u32;
            if let Some(walker) = start(&mut rows, &mut runs_into) {
                walkers[j] = walker;
                j += 1;
            } else {
                walkers.swap_remove(j);
            }
        }
    }
    // Replace the links of each cycle of walks with its number (marked by the top bit), and
    // sort the vertices by cycle.
    const LABELED: u32 = 1 << 31;
    let mut cycles = 0;
    for x in 0..runs_into.len() {
        if runs_into[x] & LABELED != 0 {
            continue;
        }
        let mut y = x;
        while runs_into[y] & LABELED == 0 {
            y = std::mem::replace(&mut runs_into[y], LABELED | cycles) as usize;
        }
        cycles += 1;
    }
    let mut starts = vec![0u32; cycles as usize + 1];
    for row in &mut rows {
        *row = u64::from(runs_into[*row as u32 as usize] & !LABELED);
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

fn tarjan<I>(n: usize, neighbors: impl Fn(usize) -> I) -> StronglyConnectedComponent
where
    I: Iterator<Item = u32>,
{
    // The front holds the active stack; completed components grow from the back.
    // Each open vertex is numbered by its one-based position on the stack.
    let mut vertices = vec![0; n];
    let mut order = vec![0; n];
    let mut path = Vec::with_capacity(n);
    let mut starts = Vec::with_capacity(n + 1);
    let mut end = n;
    starts.push(n as u32);
    for root in 0..n {
        if order[root] != 0 {
            continue;
        }
        let (mut first, mut low, mut row) = (1, 1, neighbors(root));
        let mut len = 1;
        vertices[0] = root as u32;
        order[root] = 1;
        loop {
            if let Some(v) = row.next() {
                let rank = &mut order[v as usize];
                if *rank != 0 {
                    low = low.min(*rank);
                } else {
                    path.push((first, low, row));
                    vertices[len] = v;
                    len += 1;
                    *rank = len as u32;
                    (first, low, row) = (*rank, *rank, neighbors(v as usize));
                }
            } else {
                if low == first {
                    while len >= first as usize {
                        len -= 1;
                        let v = vertices[len];
                        order[v as usize] = u32::MAX;
                        end -= 1;
                        vertices[end] = v;
                    }
                    starts.push(end as u32);
                }
                let Some((p, l, rest)) = path.pop() else {
                    break;
                };
                (first, low, row) = (p, l.min(low), rest);
            }
        }
    }
    starts.reverse();
    StronglyConnectedComponent { vertices, starts }
}

struct TimedGraph {
    vertices: Vec<u32>,
    offsets: Vec<u32>,
    edges: Vec<(u32, u32)>,
}

impl TimedGraph {
    fn with_capacity(n: usize, m: usize) -> Self {
        let mut offsets = Vec::with_capacity(n + 1);
        offsets.push(0);
        Self {
            vertices: Vec::with_capacity(n),
            offsets,
            edges: Vec::with_capacity(m),
        }
    }

    fn row(&self, v: usize) -> &[(u32, u32)] {
        &self.edges[self.offsets[v] as usize..self.offsets[v + 1] as usize]
    }

    // The first split discards edges crossing final components. After that, every
    // remaining edge lies in an SCC at hi, and no merge occurs before lo.
    fn split(self, mut lo: u32, hi: u32, first: bool, events: &mut Vec<(usize, usize, usize)>) {
        let n = self.vertices.len();
        if !first && lo == hi {
            // One insertion merges at most one set of SCCs. Its members are
            // exactly the non-isolated vertices left in this interval.
            let active = self
                .offsets
                .windows(2)
                .zip(&self.vertices)
                .filter_map(|(w, &v)| (w[0] != w[1]).then_some(v));
            let root = active.clone().min().unwrap();
            for v in active {
                if v != root {
                    events.push((lo as usize, root as usize, v as usize));
                }
            }
            return;
        }
        let (mid, parts) = loop {
            let mid = if first {
                hi
            } else {
                hi - (hi - lo).div_ceil(3)
            };
            let parts = tarjan(n, |v| {
                self.row(v)
                    .iter()
                    .filter_map(|&(w, t)| (t <= mid).then_some(w))
            });
            if parts.has_loop() {
                break (mid, parts);
            }
            if mid == hi {
                return;
            }
            lo = mid + 1;
        };
        let mut ids = vec![(0u32, 0u32); n];
        let mut count = 0;
        for (c, part) in parts.components().rev().enumerate() {
            for &u in part {
                ids[u as usize] = (c as u32, count);
                count += u32::from(part.len() > 1);
            }
        }
        let mut left = Self::with_capacity(count as usize, self.edges.len());
        let mut right = Self::with_capacity(parts.size(), self.edges.len());
        let mut last = 0;
        let mut remap = 0;
        for (c, part) in parts.components().rev().enumerate() {
            if let [u] = *part {
                if mid < hi {
                    right.vertices.push(self.vertices[u as usize]);
                    for &(v, t) in self.row(u as usize) {
                        right.edges.push((ids[v as usize].0, t));
                    }
                    right.offsets.push(right.edges.len() as u32);
                }
                continue;
            }
            let begin = left.vertices.len();
            let start = left.edges.len();
            let mut root = u32::MAX;
            let mut max_time = 0;
            for &u in part {
                let u = u as usize;
                let orig = self.vertices[u];
                root = root.min(orig);
                for &(v, t) in self.row(u) {
                    let (to, local) = ids[v as usize];
                    if to != c as u32 {
                        if mid < hi {
                            right.edges.push((to, t));
                        }
                    } else if t <= mid {
                        left.edges.push((local - remap, t));
                        max_time = max_time.max(t);
                    }
                }
                left.vertices.push(orig);
                left.offsets.push(left.edges.len() as u32);
            }
            if mid < hi {
                right.vertices.push(root);
                right.offsets.push(right.edges.len() as u32);
            }
            // In a directed cycle the last edge merges all members at once.
            if max_time == lo || left.edges.len() - start == part.len() {
                for &v in &left.vertices[begin..] {
                    if v != root {
                        events.push((max_time as usize, root as usize, v as usize));
                    }
                }
                remap += part.len() as u32;
                left.vertices.truncate(begin);
                left.offsets.truncate(begin + 1);
                left.edges.truncate(start);
            } else {
                last = last.max(max_time);
            }
        }
        drop(self);
        drop(ids);
        drop(parts);
        if !left.edges.is_empty() {
            left.split(lo, last, false, events);
        }
        if !right.edges.is_empty() {
            right.split(mid + 1, hi, false, events);
        }
    }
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
        let scc = DirectedEdgeListGraph::from_edges(n, edges.iter().copied())
            .strongly_connected_components();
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
            let graphs: Vec<Vec<_>> = (0..1u32 << (n * n))
                .map(|mask| {
                    (0..n * n)
                        .filter(|&i| mask >> i & 1 != 0)
                        .map(|i| (i / n, i % n))
                        .collect()
                })
                .collect();
            for edges in &graphs {
                check(n, edges);
            }
            // Graphs below 64 vertices always take Tarjan's algorithm.
            for part in graphs.chunks(36) {
                let edges: Vec<_> = part
                    .iter()
                    .enumerate()
                    .flat_map(|(i, edges)| edges.iter().map(move |&(u, v)| (u + i * n, v + i * n)))
                    .collect();
                check(n * part.len(), &edges);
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

    #[test]
    fn incremental_scc() {
        let mut rng = Xorshift::default();
        for n in 0..=20 {
            let trials = if n == 0 { 1 } else { 1_200 };
            for k in 0..trials {
                let edges: Vec<_> = match k {
                    0 => Vec::new(),
                    1 => (0..n).map(|v| (v, (v + 1) % n)).collect(),
                    2 => (1..n)
                        .map(|v| (v - 1, v))
                        .chain((1..n).rev().map(|v| (v, v - 1)))
                        .collect(),
                    3 => (0..n)
                        .flat_map(|u| [(u, u), (u, 0), (u, 0), (0, u)])
                        .collect(),
                    _ => (0..rng.random(0..=4 * n))
                        .map(|_| rng.random((0..n, 0..n)))
                        .collect(),
                };
                let graph = DirectedEdgeListGraph::from_edges(n, edges);
                let mut events = graph.incremental_scc().into_iter().peekable();
                let mut ids: Vec<_> = (0..n).collect();
                let mut reach: Vec<_> = (0..n).map(|u| 1u32 << u).collect();
                for (t, &(u, v)) in graph.edges().enumerate() {
                    while let Some((_, a, b)) = events.next_if(|&(time, _, _)| time == t) {
                        assert_eq!(ids[a], a);
                        assert_eq!(ids[b], b);
                        assert_ne!(a, b);
                        for id in &mut ids {
                            if *id == b {
                                *id = a;
                            }
                        }
                    }
                    let to = reach[v];
                    for row in &mut reach {
                        if *row >> u & 1 != 0 {
                            *row |= to;
                        }
                    }
                    for i in 0..n {
                        for j in 0..i {
                            assert_eq!(
                                ids[i] == ids[j],
                                (reach[i] >> j) & (reach[j] >> i) & 1 != 0
                            );
                        }
                    }
                }
                assert_eq!(events.next(), None);
            }
        }
    }
}
