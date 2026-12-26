use super::{
    AbelianGroup, DepthComponent, DfsPreorderComponent, EdgeChildComponent, ParentEdgeComponent,
    RecordParent, RecordXorBottomUpOrder, XorLinkedRootedTree,
};

#[derive(Clone, Copy, Debug)]
pub enum ContourFoldQuery<T> {
    Add { v: usize, x: T },
    Fold { v: usize, l: usize, r: usize },
}

#[derive(Clone, Copy, Debug)]
pub enum ContourAddQuery<T> {
    Add { v: usize, l: usize, r: usize, x: T },
    Get { v: usize },
}

#[derive(Clone, Debug)]
pub struct ContourQueryRange {
    comp_range: Vec<usize>,
    info_ranges: Vec<(u32, u32)>,
    infos: Vec<ContourInfo>,
    local_info: Vec<(usize, usize)>,
    local_offsets: Vec<usize>,
    local_masks: Vec<u32>,
}

impl ContourQueryRange {
    pub fn component_sizes(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.comp_range.windows(2).map(|range| range[1] - range[0])
    }

    pub fn build_point_add<M>(&self, values: &[M::T]) -> ContourQueryPointAdd<'_, M>
    where
        M: AbelianGroup,
    {
        assert_eq!(values.len(), self.info_ranges.len());
        let mut data = vec![M::unit(); self.comp_range[self.comp_range.len() - 1]];
        for (v, value) in values.iter().enumerate() {
            self.for_each_index(v, |c, i| {
                M::operate_assign(&mut data[self.comp_range[c] + i], value)
            });
        }
        for range in self.comp_range.windows(2) {
            let data = &mut data[range[0]..range[1]];
            for i in 0..data.len() {
                if let Some([x, .., y]) = data.get_mut(i..=i | (i + 1)) {
                    M::operate_assign(y, x);
                }
            }
        }
        ContourQueryPointAdd {
            geometry: self,
            data,
        }
    }

    /// Calls `f(component, index)` for each position representing `v`.
    pub fn for_each_index(&self, v: usize, mut f: impl FnMut(usize, usize)) {
        let (start, end) = self.info_ranges[v];
        for info in &self.infos[start as usize..end as usize] {
            f(info.comp as usize, info.dep as usize);
        }
        let (local, index) = self.local_info[v];
        f(
            self.comp_range.len() - 1 - self.local_offsets.len() + local,
            index,
        );
    }

    /// Calls `f(component, start, end)` for disjoint ranges at distances in `l..r` from `v`.
    pub fn for_each_contour_range(
        &self,
        v: usize,
        l: usize,
        r: usize,
        mut f: impl FnMut(usize, usize, usize),
    ) {
        let (start, end) = self.info_ranges[v];
        for info in &self.infos[start as usize..end as usize] {
            let comp = (info.comp ^ 1) as usize;
            let start = self.comp_range[comp];
            let len = self.comp_range[comp + 1] - start;
            let lo = l.saturating_sub(info.dep as usize).min(len);
            let hi = r.saturating_sub(info.dep as usize).min(len);
            if lo < hi {
                f(comp, lo, hi);
            }
        }
        let (local, index) = self.local_info[v];
        let comp = self.comp_range.len() - 1 - self.local_offsets.len() + local;
        let len = self.comp_range[comp + 1] - self.comp_range[comp];
        let lo = l.min(len + 1);
        let hi = r.min(len + 1);
        if lo < hi {
            let offset = self.local_offsets[local] + index * (len + 2);
            let mut mask = self.local_masks[offset + hi] ^ self.local_masks[offset + lo];
            while mask != 0 {
                let start = mask.trailing_zeros();
                let end = start + (mask >> start).trailing_ones();
                f(comp, start as usize, end as usize);
                mask &= mask.wrapping_add(1 << start);
            }
        }
    }
}

pub struct ContourQueryPointAdd<'a, M>
where
    M: AbelianGroup,
{
    geometry: &'a ContourQueryRange,
    // A binary indexed tree per component.
    data: Vec<M::T>,
}

impl<M> ContourQueryPointAdd<'_, M>
where
    M: AbelianGroup,
{
    pub fn update(&mut self, v: usize, value: M::T) {
        self.geometry.for_each_index(v, |c, mut i| {
            let range = &self.geometry.comp_range[c..c + 2];
            let data = &mut self.data[range[0]..range[1]];
            while let Some(x) = data.get_mut(i) {
                M::operate_assign(x, &value);
                i |= i + 1;
            }
        });
    }

    pub fn fold(&self, v: usize, l: usize, r: usize) -> M::T {
        let mut result = M::unit();
        self.geometry.for_each_contour_range(
            v,
            l,
            r,
            #[inline(always)]
            |c, start, end| {
                let range = &self.geometry.comp_range[c..c + 2];
                let data = &self.data[range[0]..range[1]];
                let (mut i, mut j) = (end, start);
                while i > start {
                    M::operate_assign(&mut result, &data[i - 1]);
                    i &= i - 1;
                }
                while j > i {
                    M::rinv_operate_assign(&mut result, &data[j - 1]);
                    j &= j - 1;
                }
            },
        );
        result
    }
}

impl<D, H, PE, EC> XorLinkedRootedTree<RecordParent, D, H, PE, EC, RecordXorBottomUpOrder>
where
    D: DfsPreorderComponent,
    H: DepthComponent,
    PE: ParentEdgeComponent,
    EC: EdgeChildComponent,
{
    /// Preprocesses the tree for online contour queries. If all operations are known in
    /// advance, `contour_fold_batch` and `contour_add_batch` are faster.
    pub fn contour_query_range(&self) -> ContourQueryRange {
        let (positions, mut nodes) = self.contour_nodes(|_, _| {});
        let n = nodes.len();
        let mut builder = RangeBuilder {
            distances: vec![0; n],
            infos: Vec::with_capacity(n * (n.ilog2() as usize + 1)),
            comp_range: vec![0],
            local_info: vec![(0, 0); n],
            local_offsets: Vec::new(),
            local_sizes: Vec::new(),
            local_masks: Vec::new(),
        };
        builder.build(&mut nodes);
        let RangeBuilder {
            infos: unordered,
            mut comp_range,
            local_info,
            local_offsets,
            local_sizes,
            local_masks,
            ..
        } = builder;
        for len in local_sizes {
            comp_range.push(comp_range[comp_range.len() - 1] + len);
        }
        let mut ends = vec![0u32; n + 1];
        for &(position, _) in &unordered {
            ends[position as usize + 1] += 1;
        }
        for i in 0..n {
            ends[i + 1] += ends[i];
        }
        let info_ranges = positions
            .iter()
            .map(|&p| (ends[p as usize], ends[p as usize + 1]))
            .collect();
        let mut infos = vec![ContourInfo { comp: 0, dep: 0 }; unordered.len()];
        for (position, info) in unordered {
            let end = &mut ends[position as usize];
            infos[*end as usize] = info;
            *end += 1;
        }
        ContourQueryRange {
            comp_range,
            info_ranges,
            infos,
            local_info: positions.iter().map(|&p| local_info[p as usize]).collect(),
            local_offsets,
            local_masks,
        }
    }

    /// Returns the folds in query order. `Fold` includes all vertices at
    /// distances in `l..r` from `v`. Uses O((n + q) log² n) time and O(n + q) space.
    pub fn contour_fold_batch<M>(
        &self,
        values: &[M::T],
        queries: impl IntoIterator<Item = ContourFoldQuery<M::T>>,
    ) -> Vec<M::T>
    where
        M: AbelianGroup<T: Copy>,
    {
        use ContourFoldQuery::*;
        self.contour_batch::<M, false>(
            values,
            queries.into_iter().map(|q| match q {
                Add { v, x } => (v, 0, 0, Some(x)),
                Fold { v, l, r } => (v, l, r, None),
            }),
        )
    }

    /// Returns the point values in query order. `Add` updates all vertices at
    /// distances in `l..r` from `v`. Same complexity as `contour_fold_batch`.
    pub fn contour_add_batch<M>(
        &self,
        values: &[M::T],
        queries: impl IntoIterator<Item = ContourAddQuery<M::T>>,
    ) -> Vec<M::T>
    where
        M: AbelianGroup<T: Copy>,
    {
        use ContourAddQuery::*;
        self.contour_batch::<M, true>(
            values,
            queries.into_iter().map(|q| match q {
                Add { v, l, r, x } => (v, l, r, Some(x)),
                Get { v } => (v, 0, 0, None),
            }),
        )
    }

    fn contour_batch<M, const RANGE_ADD: bool>(
        &self,
        values: &[M::T],
        queries: impl Iterator<Item = (usize, usize, usize, Option<M::T>)>,
    ) -> Vec<M::T>
    where
        M: AbelianGroup<T: Copy>,
    {
        let n = self.vertices_size();
        assert_eq!(values.len(), n);
        let mut weights = vec![M::unit(); if RANGE_ADD { 0 } else { n }];
        let (positions, mut nodes) = self.contour_nodes(|v, position| {
            if !RANGE_ADD {
                weights[position] = values[v];
            }
        });
        let q = queries.size_hint().0;
        let mut events = Vec::with_capacity(2 * q);
        let mut answers = Vec::with_capacity(q);
        let mut updates = Vec::with_capacity(q);
        for (v, l, r, update) in queries {
            let vertex = positions[v];
            let r = r.min(n);
            let id = if let Some(x) = update {
                if RANGE_ADD && l >= r {
                    continue;
                }
                let id = updates.len();
                updates.push(x);
                id
            } else {
                let id = answers.len();
                answers.push(if RANGE_ADD { values[v] } else { M::unit() });
                if !RANGE_ADD && l >= r {
                    continue;
                }
                id
            };
            events.push(Event {
                vertex,
                l: l as u32,
                r: r as u32,
                id: id as u32,
            });
        }
        let mut solver = Solver::<M, RANGE_ADD> {
            answers: &mut answers,
            updates: &updates,
            location: vec![0; n],
            distances: vec![0; n],
            rows: vec![[0; SMALL]; SMALL + 1],
            blocks: Vec::new(),
        };
        let len = events.len();
        events.resize(2 * len, Event::default());
        let (events, buffer) = events.split_at_mut(len);
        solver.solve(&mut nodes, &mut weights, events, buffer);
        answers
    }

    // Preorder positions and the DFS intervals in that order.
    fn contour_nodes(&self, mut place: impl FnMut(usize, usize)) -> (Vec<u32>, Vec<Node>) {
        let n = self.vertices_size();
        // The first field starts as subtree size. Assign children from the end
        // of their parent's DFS interval, leaving its own index plus one.
        let mut info = vec![(1u32, 0u32); n];
        for &v in self.xor_bottom_up_order() {
            info[self.parent(v)].0 += info[v].0;
        }
        let mut nodes = vec![
            Node {
                position: 0,
                depth: 0,
                size: n as u32,
            };
            n
        ];
        place(self.root(), 0);
        for v in self.xor_top_down_order() {
            let p = self.parent(v);
            let (r, d) = info[p];
            let size = info[v].0;
            let position = r - size;
            info[p].0 = position;
            info[v] = (r, d + 1);
            nodes[position as usize] = Node {
                position,
                depth: d + 1,
                size,
            };
            place(v, position as usize);
        }
        (info.into_iter().map(|(r, _)| r - 1).collect(), nodes)
    }
}

const SMALL: usize = 160;
const LOCAL: usize = 32;

#[derive(Clone, Copy)]
struct Node {
    position: u32,
    depth: u32,
    size: u32,
}

#[derive(Clone, Copy, Default)]
struct Event {
    vertex: u32,
    l: u32,
    // Zero denotes a point operation. Empty range operations were removed.
    r: u32,
    id: u32,
}

struct Solver<'a, M, const RANGE_ADD: bool>
where
    M: AbelianGroup,
{
    answers: &'a mut [M::T],
    updates: &'a [M::T],
    location: Vec<u32>,
    distances: Vec<u32>,
    rows: Vec<[u8; SMALL]>,
    blocks: Vec<[M::T; 8]>,
}

impl<M, const RANGE_ADD: bool> Solver<'_, M, RANGE_ADD>
where
    M: AbelianGroup<T: Copy>,
{
    fn solve(
        &mut self,
        nodes: &mut [Node],
        weights: &mut [M::T],
        events: &mut [Event],
        buffer: &mut [Event],
    ) {
        let n = nodes.len();
        if n <= SMALL {
            self.solve_small(nodes, weights, events);
            return;
        }
        let distances = &mut self.distances[..n];
        let (l, r) = split(nodes, distances);
        let width = *distances.iter().max().unwrap() as usize + 1;
        for (i, node) in nodes.iter().enumerate() {
            self.location[node.position as usize] =
                distances[i] * 2 + (i.wrapping_sub(l) < r - l) as u32;
        }
        let mut count = 0;
        let mut size = width;
        while size > 0 {
            count += 2 * (size / 8 + 1);
            size /= 8;
        }
        self.blocks.clear();
        self.blocks.resize(count, [M::unit(); 8]);
        let mut total = [M::unit(); 2];
        if !RANGE_ADD {
            for (i, (&d, x)) in distances.iter().zip(weights.iter()).enumerate() {
                let side = (i.wrapping_sub(l) < r - l) as usize;
                let d = d as usize;
                M::operate_assign(&mut self.blocks[2 * (d / 8) + side][d % 8], x);
            }
            let mut base = 0;
            let mut size = width;
            while size > 0 {
                let len = 2 * (size / 8 + 1);
                let (lower, upper) = self.blocks[base..].split_at_mut(len);
                for (j, block) in lower.iter_mut().enumerate() {
                    let mut sum = M::unit();
                    for x in block {
                        let next = M::operate(&sum, x);
                        *x = sum;
                        sum = next;
                    }
                    if size >= 8 {
                        upper[2 * (j / 16) + j % 2][j / 2 % 8] = sum;
                    } else {
                        total[j] = sum;
                    }
                }
                base += len;
                size /= 8;
            }
        }
        // Constant depths let the compiler unroll the table loops.
        let (left, right) = match width.ilog2() / 3 + 1 {
            1 => self.cross(events, buffer, width, total, 1),
            2 => self.cross(events, buffer, width, total, 2),
            3 => self.cross(events, buffer, width, total, 3),
            4 => self.cross(events, buffer, width, total, 4),
            5 => self.cross(events, buffer, width, total, 5),
            6 => self.cross(events, buffer, width, total, 6),
            levels => self.cross(events, buffer, width, total, levels),
        };
        if right < events.len() {
            buffer[right..].reverse();
            self.solve(
                &mut nodes[l..r],
                if RANGE_ADD {
                    &mut []
                } else {
                    &mut weights[l..r]
                },
                &mut buffer[right..],
                &mut events[right..],
            );
        }
        if left != 0 {
            remove(nodes, l, r);
            if !RANGE_ADD {
                weights.copy_within(r.., l);
            }
            self.solve(
                &mut nodes[..n - (r - l)],
                if RANGE_ADD {
                    &mut []
                } else {
                    &mut weights[..n - (r - l)]
                },
                &mut buffer[..left],
                &mut events[..left],
            );
        }
    }

    // Each pair contributes at the first cut separating it. Both sides share a
    // stack of 8-way prefix tables, with a separate block per side at each index.
    #[inline(always)]
    fn cross(
        &mut self,
        events: &[Event],
        buffer: &mut [Event],
        width: usize,
        mut total: [M::T; 2],
        levels: u32,
    ) -> (usize, usize) {
        // Reading a shallow table is faster than maintaining the totals.
        let use_total = levels >= 3;
        let (mut left, mut right) = (0, events.len());
        let blocks = &mut self.blocks[..];
        let location = &self.location[..];
        let answers = &mut *self.answers;
        let updates = self.updates;
        for e in events {
            let pos = location[e.vertex as usize];
            let side = (pos & 1) as usize;
            let d = (pos / 2) as usize;
            let id = e.id as usize;
            buffer[if side == 0 { left } else { right - 1 }] = *e;
            let keep = if e.r == 0 {
                if RANGE_ADD {
                    let x = Self::prefix_diff(blocks, side ^ 1, 0, d + 1, width, levels);
                    M::operate_assign(&mut answers[id], &M::operate(&total[side ^ 1], &x));
                } else {
                    let x = updates[id];
                    if use_total {
                        M::operate_assign(&mut total[side], &x);
                    }
                    Self::add(blocks, side, d, x, width, levels);
                }
                true
            } else {
                let complete = !RANGE_ADD && use_total && e.l == 0 && e.r as usize >= d + width;
                let lo = (e.l as usize).saturating_sub(d).min(width);
                let hi = (e.r as usize).saturating_sub(d).min(width);
                if RANGE_ADD {
                    if lo < hi {
                        let x = updates[id];
                        if lo == 0 {
                            M::operate_assign(&mut total[side], &x);
                        } else {
                            Self::add(blocks, side, lo, x, width, levels);
                        }
                        if hi < width {
                            Self::add(blocks, side, hi, M::inverse(&x), width, levels);
                        }
                    }
                } else {
                    let x = if use_total && hi - lo == width {
                        if complete {
                            M::operate(&total[0], &total[1])
                        } else {
                            total[side ^ 1]
                        }
                    } else if !use_total || lo < hi {
                        Self::prefix_diff(blocks, side ^ 1, lo, hi, width, levels)
                    } else {
                        M::unit()
                    };
                    M::operate_assign(&mut answers[id], &x);
                }
                // Even on the same side, the detour through the split vertex is an upper bound.
                !complete && (e.l as usize) < d + width
            };
            left += (keep as usize) & (side ^ 1);
            right -= (keep as usize) & side;
        }
        (left, right)
    }

    #[inline(always)]
    fn add(
        blocks: &mut [[M::T; 8]],
        side: usize,
        mut i: usize,
        x: M::T,
        mut width: usize,
        levels: u32,
    ) {
        // A sliding window selects the entries strictly after i in the block.
        const MASK: [u64; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1];
        let mut base = side;
        for _ in 0..levels {
            let block = &mut blocks[base + 2 * (i / 8)];
            let start = 7 - i % 8;
            for j in 0..8 {
                let delta = if MASK[start + j] != 0 { x } else { M::unit() };
                M::operate_assign(&mut block[j], &delta);
            }
            i /= 8;
            width /= 8;
            base += 2 * (width + 1);
        }
    }

    #[inline(always)]
    fn prefix_diff(
        blocks: &[[M::T; 8]],
        side: usize,
        mut l: usize,
        mut r: usize,
        mut width: usize,
        levels: u32,
    ) -> M::T {
        let mut sum = M::unit();
        let mut base = side;
        for _ in 0..levels {
            let hi = &blocks[base + 2 * (r / 8)][r % 8];
            let lo = &blocks[base + 2 * (l / 8)][l % 8];
            M::operate_assign(&mut sum, &M::rinv_operate(hi, lo));
            l /= 8;
            r /= 8;
            width /= 8;
            base += 2 * (width + 1);
        }
        sum
    }

    fn solve_small(&mut self, nodes: &[Node], weights: &[M::T], events: &[Event]) {
        let mut path = [0; SMALL + 1];
        let mut local = [M::unit(); SMALL];
        if !RANGE_ADD {
            local[..nodes.len()].copy_from_slice(weights);
        }
        for (x, node) in self.rows[0].iter_mut().zip(nodes) {
            *x = (node.depth + 1 - nodes[0].depth) as u8;
        }
        for (i, node) in nodes.iter().enumerate() {
            self.location[node.position as usize] = i as u32;
            let depth = (node.depth + 1 - nodes[0].depth) as usize;
            let (prev, rest) = self.rows.split_at_mut(i + 1);
            let parent = &prev[path[depth - 1]];
            path[depth] = i + 1;
            // Moving from parent to child shortens exactly the paths into its subtree.
            for (j, x) in rest[0].iter_mut().enumerate() {
                let inside = (j as u8).wrapping_sub(i as u8) < node.size as u8;
                *x = parent[j].wrapping_add(if inside { u8::MAX } else { 1 });
            }
        }
        for e in events {
            let v = self.location[e.vertex as usize] as usize;
            let id = e.id as usize;
            if e.r == 0 {
                if RANGE_ADD {
                    M::operate_assign(&mut self.answers[id], &local[v]);
                } else {
                    M::operate_assign(&mut local[v], &self.updates[id]);
                }
            } else {
                let lo = e.l.min(u8::MAX as u32) as u8;
                let hi = e.r.min(u8::MAX as u32) as u8;
                let mut sum = M::unit();
                let delta = if RANGE_ADD {
                    self.updates[id]
                } else {
                    M::unit()
                };
                for (x, &d) in local[..nodes.len()].iter_mut().zip(&self.rows[v + 1]) {
                    let inside = d.wrapping_sub(lo) < hi - lo;
                    if RANGE_ADD {
                        M::operate_assign(x, &if inside { delta } else { M::unit() });
                    } else {
                        M::operate_assign(&mut sum, &if inside { *x } else { M::unit() });
                    }
                }
                if !RANGE_ADD {
                    M::operate_assign(&mut self.answers[id], &sum);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ContourInfo {
    comp: u32,
    dep: u32,
}

struct RangeBuilder {
    distances: Vec<u32>,
    infos: Vec<(u32, ContourInfo)>,
    comp_range: Vec<usize>,
    local_info: Vec<(usize, usize)>,
    local_offsets: Vec<usize>,
    local_sizes: Vec<usize>,
    local_masks: Vec<u32>,
}

impl RangeBuilder {
    fn build(&mut self, nodes: &mut [Node]) {
        let n = nodes.len();
        if n <= LOCAL {
            self.build_local(nodes);
            return;
        }
        let distances = &mut self.distances[..n];
        let (l, r) = split(nodes, distances);
        let comp = self.comp_range.len() as u32 - 1;
        let mut widths = [0; 2];
        for (i, (node, &dep)) in nodes.iter().zip(&*distances).enumerate() {
            let side = (l..r).contains(&i) as usize;
            widths[side] = dep.max(widths[side]);
            let comp = comp + side as u32;
            self.infos.push((node.position, ContourInfo { comp, dep }));
        }
        for width in widths {
            let start = self.comp_range[self.comp_range.len() - 1];
            self.comp_range.push(start + width as usize + 1);
        }
        self.build(&mut nodes[l..r]);
        remove(nodes, l, r);
        self.build(&mut nodes[..n - (r - l)]);
    }

    fn build_local(&mut self, nodes: &[Node]) {
        let n = nodes.len();
        let offset = self.local_masks.len();
        // A path through the virtual parent can have n edges.
        let width = n + 2;
        self.local_masks.resize(offset + n * width, 0);
        let masks = &mut self.local_masks[offset..];
        let mut rows = [[0u8; LOCAL]; LOCAL + 1];
        let mut path = [0; LOCAL + 1];
        for (i, node) in nodes.iter().enumerate() {
            self.local_info[node.position as usize] = (self.local_offsets.len(), i);
            let depth = (node.depth + 1 - nodes[0].depth) as usize;
            rows[0][i] = depth as u8;
            path[depth] = i + 1;
            masks[i * width + 1] |= 1 << i;
            // Earlier vertices are outside this subtree, one farther than from its parent.
            for j in 0..i {
                let distance = rows[path[depth - 1]][j] + 1;
                rows[i + 1][j] = distance;
                rows[j + 1][i] = distance;
                masks[i * width + distance as usize + 1] |= 1 << j;
                masks[j * width + distance as usize + 1] |= 1 << i;
            }
        }
        for row in masks.chunks_exact_mut(width) {
            for d in 1..width {
                row[d] |= row[d - 1];
            }
        }
        self.local_offsets.push(offset);
        self.local_sizes.push(n);
    }
}

// A slice is a DFS forest whose roots share a (possibly virtual) parent.
// A subtree larger than half contains the middle vertex. The last such root
// is a centroid. Cut a contiguous group of its children, retaining DFS order.
fn split(nodes: &[Node], distances: &mut [u32]) -> (usize, usize) {
    let n = nodes.len();
    let half = n / 2;
    let mut first = n.div_ceil(2);
    while first > 0 && nodes[first - 1].size as usize <= half {
        first -= 1;
    }
    if first == 0 {
        for (d, node) in distances.iter_mut().zip(nodes) {
            *d = node.depth + 1 - nodes[0].depth;
        }
    } else {
        let h = nodes[first - 1].depth;
        // The LCA depth is the minimum preorder depth after the earlier
        // endpoint, up to and including the later one, minus one.
        let mut low = h + 1;
        for (node, d) in nodes[..first].iter().zip(&mut distances[..first]).rev() {
            *d = node.depth + h + 2 - 2 * low;
            low = low.min(node.depth);
        }
        low = h + 1;
        for (node, d) in nodes[first..].iter().zip(&mut distances[first..]) {
            low = low.min(node.depth);
            *d = node.depth + h + 2 - 2 * low;
        }
    }
    let mut end = first;
    while end < first + half {
        let next = end + nodes[end].size as usize;
        if next >= first + half {
            // Pick the most balanced of the prefix, the crossing child and their union.
            let before = end - first;
            let after = n - (next - first);
            if next - end > before && next - end >= after {
                first = end;
                end = next;
            } else if after > before {
                end = next;
            }
            break;
        }
        end = next;
    }
    (first, end)
}

fn remove(nodes: &mut [Node], l: usize, r: usize) {
    for (i, node) in nodes[..l].iter_mut().enumerate() {
        if i + node.size as usize >= r {
            node.size -= (r - l) as u32;
        }
    }
    nodes.copy_within(r.., l);
}

#[cfg(test)]
mod tests {
    use super::{ContourAddQuery, ContourFoldQuery, SMALL};
    use crate::{
        algebra::AdditiveOperation,
        graph::UndirectedSparseGraph,
        tools::{
            Xorshift,
            testutil::{exhaustive_sequences, sample_usize},
        },
        tree::{MixedTree, PathTree, StarTree, XorLinkedRootedTree},
    };

    #[test]
    fn test_contour_query_range() {
        let mut rng = Xorshift::default();
        let mut graphs = Vec::new();
        for n in 1..=5 {
            for parents in exhaustive_sequences(0..n, n - 1..=n - 1) {
                if parents.iter().enumerate().all(|(i, &p)| p <= i) {
                    let edges = parents.into_iter().enumerate().map(|(i, p)| (p, i + 1));
                    graphs.push(UndirectedSparseGraph::from_edges(n, edges.collect()));
                }
            }
        }
        for n in (1..=80).chain(sample_usize(&mut rng, 5, 1..=257, 10)) {
            graphs.extend([rng.random(PathTree(n)), rng.random(StarTree(n))]);
        }
        graphs.extend((0..200).map(|_| rng.random(MixedTree(1usize..80))));
        for graph in graphs {
            let n = graph.vertices_size();
            let query = XorLinkedRootedTree::builder(n)
                .with_parent()
                .with_xor_bottom_up_order()
                .build(rng.random(0..n), graph.edges.iter().copied())
                .contour_query_range();
            let mut values: Vec<_> = (0..n).map(|v| v as i64 + 1).collect();
            let mut point_add = query.build_point_add::<AdditiveOperation<_>>(&values);
            let mut data: Vec<_> = query.component_sizes().map(|n| vec![0i64; n]).collect();
            for (v, &value) in values.iter().enumerate() {
                query.for_each_index(v, |c, i| data[c][i] += value);
            }
            let updates: Vec<_> = if n <= 5 {
                (0..n)
                    .flat_map(|u| (-1..=1).map(move |delta| (u, delta)))
                    .collect()
            } else {
                (0..200)
                    .map(|_| (rng.random(0..n), rng.random(-100..=100i64)))
                    .collect()
            };
            for (u, delta) in updates {
                values[u] += delta;
                point_add.update(u, delta);
                query.for_each_index(u, |c, i| data[c][i] += delta);
                let ranges: Vec<_> = if n <= 5 {
                    (0..n)
                        .flat_map(|v| {
                            (0..=n).flat_map(move |l| (l..=n + 1).map(move |r| (v, l, r)))
                        })
                        .collect()
                } else {
                    let v = rng.random(0..n);
                    let l = rng.random(0..=n);
                    vec![(v, l, rng.random(l..=n + 1))]
                };
                for (v, l, r) in ranges {
                    let distances = graph.tree_depth(v);
                    let expected: i64 = (0..n)
                        .filter(|&u| (l..r).contains(&(distances[u] as usize)))
                        .map(|u| values[u])
                        .sum();
                    let mut actual = 0;
                    query.for_each_contour_range(v, l, r, |c, start, end| {
                        actual += data[c][start..end].iter().sum::<i64>()
                    });
                    assert_eq!(actual, expected);
                    assert_eq!(point_add.fold(v, l, r), expected);
                }
            }
        }
    }

    #[test]
    fn test_contour_batch() {
        let mut rng = Xorshift::default();
        let mut graphs = Vec::new();
        for n in [1, 2, SMALL - 1, SMALL, SMALL + 1, 1023, 1024, 1025] {
            graphs.extend([rng.random(PathTree(n)), rng.random(StarTree(n))]);
        }
        for n in sample_usize(&mut rng, 32, 1..=600, 160) {
            graphs.push(rng.random(MixedTree(n)));
        }
        for graph in graphs {
            let n = graph.vertices_size();
            let tree = XorLinkedRootedTree::builder(n)
                .with_parent()
                .with_xor_bottom_up_order()
                .build(rng.random(0..n), graph.edges.iter().copied());
            let values: Vec<_> = rng.random_iter(-100i64..=100).take(n).collect();
            let mut points = values.clone();
            let mut ranges = values.clone();
            let mut fold_queries = Vec::new();
            let mut add_queries = Vec::new();
            let mut folds = Vec::new();
            let mut gets = Vec::new();
            for i in 0..144 {
                let u = rng.random(0..n);
                let v = rng.random(0..n);
                let x = rng.random(-100i64..=100);
                let (l, r) = match i % 8 {
                    0 => (0, usize::MAX),
                    1 => (0, 0),
                    2 => (0, 1),
                    3 => (n, usize::MAX),
                    4 => (1, n),
                    _ => {
                        let l = rng.random(0..=n);
                        (l, rng.random(l..=n))
                    }
                };
                fold_queries.push(ContourFoldQuery::Add { v: u, x });
                points[u] += x;
                add_queries.push(ContourAddQuery::Add { v, l, r, x });
                let distances = graph.tree_depth(v);
                let mut sum = 0;
                for w in 0..n {
                    if (l..r).contains(&(distances[w] as usize)) {
                        sum += points[w];
                        ranges[w] += x;
                    }
                }
                fold_queries.push(ContourFoldQuery::Fold { v, l, r });
                folds.push(sum);
                add_queries.push(ContourAddQuery::Get { v: u });
                gets.push(ranges[u]);
            }
            assert_eq!(
                tree.contour_fold_batch::<AdditiveOperation<_>>(&values, fold_queries),
                folds
            );
            assert_eq!(
                tree.contour_add_batch::<AdditiveOperation<_>>(&values, add_queries),
                gets
            );
        }
    }
}
