use super::prefetch_block;

const LAG: usize = 16;

#[derive(Debug, Clone)]
pub struct TwoSatisfiability {
    vsize: usize,
    // Implications per literal `2 * x + value`: `first | rest << 32` with one-based
    // literals. `first` is 0 without implications; `rest` is 0, a second literal, or
    // `2 * vsize + 1 + i` for `overflow[i]`, a record in the same format.
    rows: Vec<u64>,
    overflow: Vec<u64>,
    forced: Vec<u32>,
    // Clauses whose rows are being prefetched.
    pending: [(u32, u32); LAG],
    clauses: usize,
}

impl TwoSatisfiability {
    pub fn new(vsize: usize) -> Self {
        Self::with_capacity(vsize, 0)
    }

    pub fn with_capacity(vsize: usize, clause_capacity: usize) -> Self {
        Self {
            vsize,
            rows: vec![0; vsize * 2],
            overflow: Vec::with_capacity(clause_capacity * 2),
            forced: Vec::new(),
            pending: [(0, 0); LAG],
            clauses: 0,
        }
    }

    /// (p_x = f) | (p_y = g)
    #[inline]
    pub fn add_clause(&mut self, x: usize, f: bool, y: usize, g: bool) {
        assert!(x < self.vsize && y < self.vsize);
        let a = (2 * x + usize::from(f)) as u32;
        let b = (2 * y + usize::from(g)) as u32;
        if a == b {
            self.forced.push(a);
            return;
        }
        if a == b ^ 1 {
            return;
        }
        let rows = self.rows.as_ptr();
        // SAFETY: `a` and `b` are literals of the `vsize` variables, as are the pending ones.
        unsafe {
            prefetch_block(&*rows.add((a ^ 1) as usize));
            prefetch_block(&*rows.add((b ^ 1) as usize));
            let (pa, pb) = std::mem::replace(&mut self.pending[self.clauses % LAG], (a, b));
            if self.clauses >= LAG {
                self.link(pa ^ 1, pb);
                self.link(pb ^ 1, pa);
            }
        }
        self.clauses += 1;
    }

    pub fn add_or(&mut self, x: usize, y: usize) {
        self.add_clause(x, true, y, true);
    }

    pub fn add_nand(&mut self, x: usize, y: usize) {
        self.add_clause(x, false, y, false);
    }

    pub fn set_true(&mut self, x: usize) {
        assert!(x < self.vsize);
        self.forced.push((2 * x + 1) as u32);
    }

    pub fn set_false(&mut self, x: usize) {
        assert!(x < self.vsize);
        self.forced.push((2 * x) as u32);
    }

    pub fn two_satisfiability(mut self) -> Option<Vec<bool>> {
        for i in self.clauses.saturating_sub(LAG)..self.clauses {
            let (a, b) = self.pending[i % LAG];
            // SAFETY: pending clauses hold literals of the `vsize` variables.
            unsafe {
                self.link(a ^ 1, b);
                self.link(b ^ 1, a);
            }
        }
        let n = self.vsize;
        // Two bits per variable: bits 0..2 are the assignment, 2..4 and 4..6 the two
        // trials (0 unset, 2 false, 3 true).
        let mut state = vec![0u8; n];
        let graph = Graph {
            rows: &self.rows,
            overflow: &self.overflow,
        };
        let mut a = Search::new();
        let mut b = Search::new();
        for &lit in &self.forced {
            if !a.start::<0>(&graph, &mut state, lit)
                || a.step::<0>(usize::MAX, &graph, &mut state) == Step::Conflict
            {
                return None;
            }
        }
        // Each unset variable is propagated both ways in alternation; the side that closes
        // first without a conflict is kept.
        for i in 0..n {
            if state[i] != 0 {
                continue;
            }
            let (lit0, lit1) = (2 * i as u32, 2 * i as u32 + 1);
            if graph.satisfied(lit0, &state) {
                state[i] = 2;
                continue;
            }
            if graph.satisfied(lit1, &state) {
                state[i] = 3;
                continue;
            }
            a.start::<2>(&graph, &mut state, lit0);
            match a.step::<2>(16, &graph, &mut state) {
                Step::Done => {
                    a.commit(&mut state);
                    continue;
                }
                Step::Conflict => {
                    a.rollback(&mut state, 0x0c);
                    b.start::<0>(&graph, &mut state, lit1);
                    if b.step::<0>(usize::MAX, &graph, &mut state) == Step::Conflict {
                        return None;
                    }
                    continue;
                }
                Step::Yield => {}
            }
            b.start::<4>(&graph, &mut state, lit1);
            let mut budget = 16;
            loop {
                match b.step::<4>(budget, &graph, &mut state) {
                    Step::Done => {
                        a.rollback(&mut state, 0x0c);
                        b.commit(&mut state);
                        break;
                    }
                    Step::Conflict => {
                        b.rollback(&mut state, 0x30);
                        if a.step::<2>(usize::MAX, &graph, &mut state) == Step::Conflict {
                            return None;
                        }
                        a.commit(&mut state);
                        break;
                    }
                    Step::Yield => {}
                }
                budget = 4;
                match a.step::<2>(budget, &graph, &mut state) {
                    Step::Done => {
                        b.rollback(&mut state, 0x30);
                        a.commit(&mut state);
                        break;
                    }
                    Step::Conflict => {
                        a.rollback(&mut state, 0x0c);
                        if b.step::<4>(usize::MAX, &graph, &mut state) == Step::Conflict {
                            return None;
                        }
                        b.commit(&mut state);
                        break;
                    }
                    Step::Yield => {}
                }
            }
        }
        Some(state.into_iter().map(|s| s & 1 != 0).collect())
    }

    /// # Safety
    /// `u` and `v` are literals of the `vsize` variables.
    #[inline]
    unsafe fn link(&mut self, u: u32, v: u32) {
        let n = self.rows.len();
        let len = self.overflow.len();
        self.overflow.reserve(1);
        // SAFETY: `u` has a row, and the slot at `len` is within the capacity. The record is
        // kept only on a spill.
        unsafe {
            let slot = self.rows.as_mut_ptr().add(u as usize);
            let row = *slot;
            let spill = row >> 32 != 0;
            self.overflow.as_mut_ptr().add(len).write(row);
            self.overflow.set_len(len + usize::from(spill));
            let rest = if spill {
                (n + 1 + len) as u64
            } else {
                row & 0xffff_ffff
            };
            *slot = u64::from(v + 1) | rest << 32;
        }
    }
}

struct Graph<'a> {
    rows: &'a [u64],
    overflow: &'a [u64],
}

impl Graph<'_> {
    /// Returns whether every literal implied by `lit` is already assigned, so that
    /// assigning `lit` changes nothing else.
    fn satisfied(&self, lit: u32, state: &[u8]) -> bool {
        let row = self.rows[lit as usize];
        let rest = (row >> 32) as usize;
        let assigned = |w: u32| state[(w >> 1) as usize] == 2 | (w & 1) as u8;
        row == 0
            || rest <= self.rows.len()
                && assigned(row as u32 - 1)
                && (rest == 0 || assigned(rest as u32 - 1))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Done,
    Conflict,
    Yield,
}

/// Breadth-first propagation of one assignment into the trial bits at `SHIFT`, or into the
/// assignment itself when `SHIFT` is 0.
struct Search {
    trail: Vec<u32>,
    head: usize,
    // The rest of the implications of the literal before `trail[head]`.
    cursor: u32,
}

impl Search {
    fn new() -> Self {
        Self {
            trail: Vec::new(),
            head: 0,
            cursor: 0,
        }
    }

    fn start<const SHIFT: u32>(&mut self, graph: &Graph, state: &mut [u8], root: u32) -> bool {
        assert!((root / 2) < state.len() as u32 && graph.rows.len() == state.len() * 2);
        self.trail.clear();
        self.head = 0;
        self.cursor = 0;
        // SAFETY: `root` is a literal of `state`'s variables.
        unsafe { self.push::<SHIFT>(graph.rows.as_ptr(), state.as_mut_ptr(), root) }
    }

    fn step<const SHIFT: u32>(
        &mut self,
        mut budget: usize,
        graph: &Graph,
        state: &mut [u8],
    ) -> Step {
        assert_eq!(graph.rows.len(), state.len() * 2);
        let n = graph.rows.len() as u32;
        let rows = graph.rows.as_ptr();
        let state = state.as_mut_ptr();
        // SAFETY: the records and the trail hold literals below `n`, and overflow indices
        // are in range.
        unsafe {
            while budget > 0 {
                let mut rest = self.cursor;
                if rest == 0 {
                    let Some(&u) = self.trail.get(self.head) else {
                        return Step::Done;
                    };
                    if let Some(&w) = self.trail.get(self.head + 16) {
                        prefetch_block(&*rows.add(w as usize));
                    }
                    self.head += 1;
                    let row = *rows.add(u as usize);
                    budget -= 1;
                    if row == 0 {
                        continue;
                    }
                    if !self.push::<SHIFT>(rows, state, row as u32 - 1) {
                        self.cursor = 0;
                        return Step::Conflict;
                    }
                    rest = (row >> 32) as u32;
                }
                while rest != 0 && budget > 0 {
                    let w = if rest <= n {
                        std::mem::take(&mut rest) - 1
                    } else {
                        let record = *graph.overflow.as_ptr().add((rest - n - 1) as usize);
                        rest = (record >> 32) as u32;
                        record as u32 - 1
                    };
                    if !self.push::<SHIFT>(rows, state, w) {
                        self.cursor = 0;
                        return Step::Conflict;
                    }
                    budget -= 1;
                }
                self.cursor = rest;
            }
        }
        if self.cursor == 0 && self.head == self.trail.len() {
            Step::Done
        } else {
            Step::Yield
        }
    }

    fn rollback(&self, state: &mut [u8], mask: u8) {
        for &w in &self.trail {
            state[(w >> 1) as usize] &= !mask;
        }
    }

    /// Makes the trial permanent. The other trial must be rolled back.
    fn commit(&self, state: &mut [u8]) {
        for &w in &self.trail {
            state[(w >> 1) as usize] = 2 | (w & 1) as u8;
        }
    }

    /// Assigns `w` unless it is already assigned; returns false on a conflict.
    ///
    /// # Safety
    /// `w` is a literal of the variables of `state`, and `rows` has a record per literal.
    unsafe fn push<const SHIFT: u32>(&mut self, rows: *const u64, state: *mut u8, w: u32) -> bool {
        // SAFETY: guaranteed by the caller.
        let s = unsafe { &mut *state.add((w >> 1) as usize) };
        let want = 2 | (w & 1) as u8;
        let assigned = *s & 3;
        if assigned != 0 {
            return assigned == want;
        }
        let trial = *s >> SHIFT & 3;
        if SHIFT != 0 && trial != 0 {
            return trial == want;
        }
        *s |= want << SHIFT;
        // SAFETY: as above.
        prefetch_block(unsafe { &*rows.add(w as usize) });
        self.trail.push(w);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{graph::DirectedEdgeListGraph, tools::Xorshift};

    // Clauses `(x, f, y, g)` mean (p_x = f) | (p_y = g).
    fn check(n: usize, clauses: &[(usize, bool, usize, bool)]) {
        let mut sat = if clauses.len().is_multiple_of(2) {
            TwoSatisfiability::new(n)
        } else {
            TwoSatisfiability::with_capacity(n, clauses.len())
        };
        for (i, &(x, f, y, g)) in clauses.iter().enumerate() {
            match (x == y && f == g, i % 3) {
                (true, 0) if f => sat.set_true(x),
                (true, 0) => sat.set_false(x),
                (false, 0) if f && g => sat.add_or(x, y),
                (false, 0) if !f && !g => sat.add_nand(x, y),
                _ => sat.add_clause(x, f, y, g),
            }
        }
        let satisfiable = if n <= 10 {
            (0..1 << n).any(|mask: usize| {
                clauses
                    .iter()
                    .all(|&(x, f, y, g)| (mask >> x & 1 != 0) == f || (mask >> y & 1 != 0) == g)
            })
        } else {
            let lit = |x: usize, value: bool| 2 * x + usize::from(value);
            let edges = clauses
                .iter()
                .flat_map(|&(x, f, y, g)| [(lit(x, !f), lit(y, g)), (lit(y, !g), lit(x, f))]);
            let graph = DirectedEdgeListGraph::from_edges(2 * n, edges);
            let ids = graph.strongly_connected_components().component_ids();
            (0..n).all(|x| ids[2 * x] != ids[2 * x + 1])
        };
        let result = sat.two_satisfiability();
        assert_eq!(result.is_some(), satisfiable, "{n} {clauses:?}");
        if let Some(values) = result {
            assert_eq!(values.len(), n);
            for &(x, f, y, g) in clauses {
                assert!(values[x] == f || values[y] == g);
            }
        }
    }

    #[test]
    fn two_satisfiability() {
        check(0, &[]);
        // Every set of clauses over two variables, including unit and tautological ones.
        let literals = [(0, false), (0, true), (1, false), (1, true)];
        let all: Vec<_> = (0..4)
            .flat_map(|i| (i..4).map(move |j| (i, j)))
            .map(|(i, j)| (literals[i].0, literals[i].1, literals[j].0, literals[j].1))
            .collect();
        for mask in 0..1 << all.len() {
            let clauses: Vec<_> = (0..all.len())
                .filter(|i| mask >> i & 1 != 0)
                .map(|i| all[i])
                .collect();
            check(2, &clauses);
        }
        let mut rng = Xorshift::default();
        for n in 1..=10 {
            for _ in 0..3000 {
                let m = rng.random(0..=4 * n);
                let clauses: Vec<_> = (0..m)
                    .map(|_| {
                        let x = rng.random(0..n);
                        let y = if rng.rand(8) == 0 {
                            x
                        } else {
                            rng.random(0..n)
                        };
                        (x, rng.rand(2) == 0, y, rng.rand(2) == 0)
                    })
                    .collect();
                check(n, &clauses);
            }
        }
        // Long implication chains make both trials yield before one closes or fails.
        for n in [17, 64, 300, 2000] {
            let mut perm: Vec<usize> = (0..n).collect();
            for i in (1..n).rev() {
                perm.swap(i, rng.random(0..=i));
            }
            for (f, g) in [(false, true), (true, false), (false, false), (true, true)] {
                // p_{perm[i]} = !f implies p_{perm[i + 1]} = g.
                let mut chain: Vec<_> = perm.windows(2).map(|w| (w[0], f, w[1], g)).collect();
                check(n, &chain);
                let (last, half) = (perm[n - 1], perm[n / 2]);
                chain.push((last, !g, half, false));
                chain.push((last, !g, half, true));
                check(n, &chain);
                chain.push((perm[0], f, perm[0], f));
                check(n, &chain);
            }
            // Chains of both polarities meet random clauses, so trials of either side
            // conflict after yielding.
            for _ in 0..40000 / n {
                let mut clauses = Vec::new();
                while clauses.len() < n {
                    let len = rng.random(1..=40);
                    let mut x = rng.random(0..n);
                    for _ in 0..len {
                        let y = rng.random(0..n);
                        clauses.push((x, rng.rand(2) == 0, y, rng.rand(2) == 0));
                        x = y;
                    }
                    let y = rng.random(0..n);
                    clauses.push((y, rng.rand(2) == 0, rng.random(0..n), rng.rand(2) == 0));
                }
                check(n, &clauses);
            }
            for density in [1, 2, 4] {
                let truth: Vec<bool> = (0..n).map(|_| rng.rand(2) == 0).collect();
                let planted: Vec<_> = (0..density * n)
                    .map(|_| {
                        let (x, y) = (rng.random(0..n), rng.random(0..n));
                        let (f, g) = (rng.rand(2) == 0, rng.rand(2) == 0);
                        let f = if truth[x] != f && truth[y] != g {
                            truth[x]
                        } else {
                            f
                        };
                        (x, f, y, g)
                    })
                    .collect();
                check(n, &planted);
                let random: Vec<_> = (0..density * n)
                    .map(|_| {
                        (
                            rng.random(0..n),
                            rng.rand(2) == 0,
                            rng.random(0..n),
                            rng.rand(2) == 0,
                        )
                    })
                    .collect();
                check(n, &random);
            }
        }
    }
}
