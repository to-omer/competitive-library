use super::{Group, Monoid};
use std::{
    collections::HashMap,
    fmt::{self, Debug},
    marker::PhantomData,
    mem::{MaybeUninit, needs_drop, swap},
};

pub struct UnionFindBase<U, F, M, P, H, L = ()>
where
    U: UnionStrategy,
    F: FindStrategy,
    M: UfMergeSpec,
    P: Monoid,
    H: UndoStrategy<UfCell<M::Data, P, L>>,
{
    cells: Vec<UfCell<M::Data, P, L>>,
    merger: M,
    history: H::History,
    _marker: PhantomData<fn() -> (U, F)>,
}

impl<U, F, M, P, H, L> Clone for UnionFindBase<U, F, M, P, H, L>
where
    U: UnionStrategy,
    F: FindStrategy,
    M: UfMergeSpec<Data: Clone> + Clone,
    L: Clone,
    P: Monoid,
    H: UndoStrategy<UfCell<M::Data, P, L>, History: Clone>,
{
    fn clone(&self) -> Self {
        Self {
            cells: self.cells.clone(),
            merger: self.merger.clone(),
            history: self.history.clone(),
            _marker: self._marker,
        }
    }
}

impl<U, F, M, P, H, L> Debug for UnionFindBase<U, F, M, P, H, L>
where
    U: UnionStrategy,
    F: FindStrategy,
    M: UfMergeSpec<Data: Debug>,
    P: Monoid<T: Debug>,
    H: UndoStrategy<UfCell<M::Data, P, L>, History: Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnionFindBase")
            .field("cells", &self.cells)
            .field("history", &self.history)
            .finish()
    }
}

pub struct UfCell<D, P, L = ()>
where
    P: Monoid,
{
    // Roots store `!info` and initialized data; children store a parent and no data.
    parent_or_info: i32,
    next: L,
    data: MaybeUninit<D>,
    potential: P::T,
}

impl<D, P, L> Clone for UfCell<D, P, L>
where
    D: Clone,
    L: Clone,
    P: Monoid,
{
    fn clone(&self) -> Self {
        let is_root = self.is_root();
        let potential = if is_root {
            P::unit()
        } else {
            self.potential.clone()
        };
        Self {
            parent_or_info: self.parent_or_info,
            next: self.next.clone(),
            data: if is_root {
                MaybeUninit::new(self.data().clone())
            } else {
                MaybeUninit::uninit()
            },
            potential,
        }
    }
}

impl<D, P, L> Debug for UfCell<D, P, L>
where
    D: Debug,
    P: Monoid<T: Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(info) = self.root_info() {
            f.debug_tuple("Root").field(&(info, self.data())).finish()
        } else {
            f.debug_tuple("Child")
                .field(&(self.parent().unwrap(), &self.potential))
                .finish()
        }
    }
}

impl<D, P, L> UfCell<D, P, L>
where
    P: Monoid,
{
    fn root(i: usize, info: u32, data: D) -> Self
    where
        L: MemberStrategy,
    {
        let potential = P::unit();
        Self {
            parent_or_info: !(info as i32),
            next: L::singleton(i),
            data: MaybeUninit::new(data),
            potential,
        }
    }

    fn root_info(&self) -> Option<u32> {
        (self.parent_or_info < 0).then_some((!self.parent_or_info) as u32)
    }

    fn set_root_info(&mut self, info: u32) {
        self.parent_or_info = !(info as i32);
    }

    fn parent(&self) -> Option<usize> {
        (self.parent_or_info >= 0).then_some(self.parent_or_info as usize)
    }

    fn set_child(&mut self, parent: usize, potential: P::T) {
        let was_root = self.is_root();
        // Mark the data as unowned before its destructor can unwind.
        self.parent_or_info = parent as i32;
        if needs_drop::<D>() && was_root {
            unsafe { self.data.assume_init_drop() };
        }
        self.potential = potential;
    }

    fn is_root(&self) -> bool {
        self.parent_or_info < 0
    }

    fn data(&self) -> &D {
        unsafe { self.data.assume_init_ref() }
    }

    fn data_mut(&mut self) -> &mut D {
        unsafe { self.data.assume_init_mut() }
    }
}

impl<D, P, L> Drop for UfCell<D, P, L>
where
    P: Monoid,
{
    fn drop(&mut self) {
        if needs_drop::<D>() && self.is_root() {
            unsafe { self.data.assume_init_drop() };
        }
    }
}

pub trait MemberStrategy {
    fn singleton(index: usize) -> Self;
}

impl MemberStrategy for () {
    fn singleton(_: usize) {}
}

#[derive(Clone, Copy, Debug)]
pub struct MemberLink(u32);

impl MemberStrategy for MemberLink {
    fn singleton(index: usize) -> Self {
        Self(index as u32)
    }
}

pub trait FindStrategy {
    const CHENGE_ROOT: bool;
}

pub enum PathCompression {}

impl FindStrategy for PathCompression {
    const CHENGE_ROOT: bool = true;
}

impl FindStrategy for () {
    const CHENGE_ROOT: bool = false;
}

pub trait UnionStrategy {
    fn single_info() -> u32;
    fn check_directoin(parent: &u32, child: &u32) -> bool;
    fn unite(parent: &u32, child: &u32) -> u32;
}

pub enum UnionBySize {}

impl UnionStrategy for UnionBySize {
    fn single_info() -> u32 {
        1
    }

    fn check_directoin(parent: &u32, child: &u32) -> bool {
        parent >= child
    }

    fn unite(parent: &u32, child: &u32) -> u32 {
        parent + child
    }
}

pub enum UnionByRank {}

impl UnionStrategy for UnionByRank {
    fn single_info() -> u32 {
        0
    }

    fn check_directoin(parent: &u32, child: &u32) -> bool {
        parent >= child
    }

    fn unite(parent: &u32, child: &u32) -> u32 {
        parent + (parent == child) as u32
    }
}

impl UnionStrategy for () {
    fn single_info() -> u32 {
        0
    }

    fn check_directoin(_parent: &u32, _child: &u32) -> bool {
        false
    }

    fn unite(_parent: &u32, _child: &u32) -> u32 {
        0
    }
}

pub trait UfMergeSpec {
    type Data;
    fn merge(&mut self, to: &mut Self::Data, from: &mut Self::Data);
}

#[derive(Debug, Clone)]
pub struct FnMerger<T, F> {
    f: F,
    _marker: PhantomData<fn() -> T>,
}

impl<T, F> UfMergeSpec for FnMerger<T, F>
where
    F: FnMut(&mut T, &mut T),
{
    type Data = T;

    fn merge(&mut self, to: &mut Self::Data, from: &mut Self::Data) {
        (self.f)(to, from)
    }
}

impl UfMergeSpec for () {
    type Data = ();

    fn merge(&mut self, _to: &mut Self::Data, _from: &mut Self::Data) {}
}

pub trait UndoStrategy<T> {
    const UNDOABLE: bool;

    type History: Default;

    fn unite(history: &mut Self::History, x: usize, y: usize, cells: &[T]);

    fn undo_unite(history: &mut Self::History, cells: &mut [T]);
}

pub enum Undoable {}

impl<T> UndoStrategy<T> for Undoable
where
    T: Clone,
{
    const UNDOABLE: bool = true;

    type History = Vec<[(u32, T); 2]>;

    fn unite(history: &mut Self::History, x: usize, y: usize, cells: &[T]) {
        let cx = cells[x].clone();
        let cy = cells[y].clone();
        history.push([(x as u32, cx), (y as u32, cy)]);
    }

    fn undo_unite(history: &mut Self::History, cells: &mut [T]) {
        if let Some([(x, cx), (y, cy)]) = history.pop() {
            cells[x as usize] = cx;
            cells[y as usize] = cy;
        }
    }
}

impl<T> UndoStrategy<T> for () {
    const UNDOABLE: bool = false;

    type History = ();

    fn unite(_history: &mut Self::History, _x: usize, _y: usize, _cells: &[T]) {}

    fn undo_unite(_history: &mut Self::History, _cells: &mut [T]) {}
}

impl<U, F, P, H, L> UnionFindBase<U, F, (), P, H, L>
where
    U: UnionStrategy,
    F: FindStrategy,
    P: Monoid,
    H: UndoStrategy<UfCell<(), P, L>>,
    L: MemberStrategy,
{
    pub fn new(n: usize) -> Self {
        let cells: Vec<_> = (0..n)
            .map(|i| UfCell::root(i, U::single_info(), ()))
            .collect();
        Self {
            cells,
            merger: (),
            history: Default::default(),
            _marker: PhantomData,
        }
    }
    pub fn push(&mut self) {
        self.cells
            .push(UfCell::root(self.cells.len(), U::single_info(), ()));
    }
}

impl<U, F, T, Merge, P, H, L> UnionFindBase<U, F, FnMerger<T, Merge>, P, H, L>
where
    U: UnionStrategy,
    F: FindStrategy,
    Merge: FnMut(&mut T, &mut T),
    P: Monoid,
    H: UndoStrategy<UfCell<T, P, L>>,
    L: MemberStrategy,
{
    pub fn new_with_merger(n: usize, mut init: impl FnMut(usize) -> T, merge: Merge) -> Self {
        let cells: Vec<_> = (0..n)
            .map(|i| UfCell::root(i, U::single_info(), init(i)))
            .collect();
        Self {
            cells,
            merger: FnMerger {
                f: merge,
                _marker: PhantomData,
            },
            history: Default::default(),
            _marker: PhantomData,
        }
    }
}

impl<F, M, P, H, L> UnionFindBase<UnionBySize, F, M, P, H, L>
where
    F: FindStrategy,
    M: UfMergeSpec,
    P: Monoid,
    H: UndoStrategy<UfCell<M::Data, P, L>>,
{
    pub fn size(&mut self, x: usize) -> usize {
        let root = self.find_root(x);
        self.root_info(root).unwrap() as usize
    }
}

impl<U, F, M, P, H, L> UnionFindBase<U, F, M, P, H, L>
where
    U: UnionStrategy,
    F: FindStrategy,
    M: UfMergeSpec,
    P: Monoid,
    H: UndoStrategy<UfCell<M::Data, P, L>>,
{
    pub fn same(&mut self, x: usize, y: usize) -> bool {
        self.find_root(x) == self.find_root(y)
    }

    pub fn merge_data(&mut self, x: usize) -> &M::Data {
        let root = self.find_root(x);
        self.cells[root].data()
    }

    pub fn merge_data_mut(&mut self, x: usize) -> &mut M::Data {
        let root = self.find_root(x);
        self.cells[root].data_mut()
    }

    pub fn roots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.cells.len()).filter(|&x| self.cells[x].is_root())
    }

    pub fn all_group_members(&mut self) -> HashMap<usize, Vec<usize>> {
        let mut groups_map = HashMap::new();
        for x in 0..self.cells.len() {
            let r = self.find_root(x);
            groups_map.entry(r).or_insert_with(Vec::new).push(x);
        }
        groups_map
    }

    pub fn find(&mut self, x: usize) -> (usize, P::T) {
        let Some(mut current) = self.cells[x].parent() else {
            return (x, P::unit());
        };
        let mut potential = self.cells[x].potential.clone();
        let mut child = x;
        while let Some(parent) = self.cells[current].parent() {
            potential = P::operate(&self.cells[current].potential, &potential);
            if F::CHENGE_ROOT {
                let step = P::operate(&self.cells[current].potential, &self.cells[child].potential);
                self.cells[child].set_child(parent, step);
            }
            child = current;
            current = parent;
        }
        (current, potential)
    }

    pub fn find_root(&mut self, x: usize) -> usize {
        let mut current = x;
        while let Some(parent) = self.cells[current].parent() {
            if F::CHENGE_ROOT
                && let Some(parent_parent) = self.cells[parent].parent()
            {
                let potential = P::operate(
                    &self.cells[parent].potential,
                    &self.cells[current].potential,
                );
                self.cells[current].set_child(parent_parent, potential);
            }
            current = parent;
        }
        current
    }

    pub fn unite_noninv(&mut self, x: usize, y: usize, potential: P::T) -> bool {
        let (rx, potx) = self.find(x);
        let ry = self.find_root(y);
        if rx == ry || y != ry {
            return false;
        }
        self.merge_roots(rx, ry);
        let info = U::unite(&self.root_info(rx).unwrap(), &self.root_info(ry).unwrap());
        self.set_root_info(rx, info);
        self.cells[ry].set_child(rx, P::operate(&potx, &potential));
        true
    }

    fn merge_roots(&mut self, x: usize, y: usize) {
        H::unite(&mut self.history, x, y, &self.cells);
        let [a, b] = self.cells.get_disjoint_mut([x, y]).unwrap();
        self.merger.merge(a.data_mut(), b.data_mut());
        // Joining the two cycles only changes the roots saved for undo.
        swap(&mut a.next, &mut b.next);
    }

    fn root_info(&self, x: usize) -> Option<u32> {
        self.cells[x].root_info()
    }

    fn set_root_info(&mut self, x: usize, info: u32) {
        self.cells[x].set_root_info(info);
    }
}

impl<U, F, M, P, H, L> UnionFindBase<U, F, M, P, H, L>
where
    U: UnionStrategy,
    F: FindStrategy,
    M: UfMergeSpec,
    P: Group,
    H: UndoStrategy<UfCell<M::Data, P, L>>,
{
    pub fn difference(&mut self, x: usize, y: usize) -> Option<P::T> {
        let (rx, potx) = self.find(x);
        let (ry, poty) = self.find(y);
        if rx == ry {
            Some(P::operate(&P::inverse(&potx), &poty))
        } else {
            None
        }
    }

    /// Returns the roots `(parent, child)` that were joined, or `None` if already in one component.
    /// They let the caller merge data kept outside, passing `()` as the potential of `UnionFind`.
    pub fn unite_with(&mut self, x: usize, y: usize, potential: P::T) -> Option<(usize, usize)> {
        let (mut rx, potx) = self.find(x);
        let (mut ry, poty) = self.find(y);
        if rx == ry {
            return None;
        }
        let mut xinfo = self.root_info(rx).unwrap();
        let mut yinfo = self.root_info(ry).unwrap();
        let inverse = !U::check_directoin(&xinfo, &yinfo);
        let potential = if inverse {
            P::rinv_operate(&poty, &P::operate(&potx, &potential))
        } else {
            P::operate(&potx, &P::rinv_operate(&potential, &poty))
        };
        if inverse {
            swap(&mut rx, &mut ry);
            swap(&mut xinfo, &mut yinfo);
        }
        self.merge_roots(rx, ry);
        self.set_root_info(rx, U::unite(&xinfo, &yinfo));
        self.cells[ry].set_child(rx, potential);
        Some((rx, ry))
    }

    pub fn unite(&mut self, x: usize, y: usize) -> bool {
        self.unite_with(x, y, P::unit()).is_some()
    }
}

impl<U, M, P, H, L> UnionFindBase<U, (), M, P, H, L>
where
    U: UnionStrategy,
    M: UfMergeSpec,
    P: Monoid,
    H: UndoStrategy<UfCell<M::Data, P, L>>,
{
    pub fn undo(&mut self) {
        H::undo_unite(&mut self.history, &mut self.cells);
    }

    pub fn parent(&self, u: usize) -> Option<usize> {
        self.cells[u].parent()
    }
}

impl<U, M, P, L> UnionFindBase<U, (), M, P, Undoable, L>
where
    U: UnionStrategy,
    M: UfMergeSpec<Data: Clone>,
    P: Monoid,
    L: Clone,
{
    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    /// Returns the parent and child roots of the union that `undo` reverts next.
    pub fn last_union(&self) -> Option<(usize, usize)> {
        self.history
            .last()
            .map(|[(u, _), (v, _)]| (*u as usize, *v as usize))
    }

    /// Undoes unions until `history_len()` is at most the given length.
    pub fn rollback(&mut self, history_len: usize) {
        while self.history.len() > history_len {
            self.undo();
        }
    }
}

impl<U, F, M, P, H> UnionFindBase<U, F, M, P, H, MemberLink>
where
    U: UnionStrategy,
    F: FindStrategy,
    M: UfMergeSpec,
    P: Monoid,
    H: UndoStrategy<UfCell<M::Data, P, MemberLink>>,
{
    /// Enumerates the component of x in time proportional to its size.
    pub fn members(&self, x: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(x), move |&v| {
            let next = self.cells[v].next.0 as usize;
            (next != x).then_some(next)
        })
    }
}

/// Component membership and size. Use `UnionFindWithMembers` to enumerate a component.
pub type UnionFind = UnionFindBase<UnionBySize, PathCompression, (), (), ()>;
/// Links the members of each component for enumeration.
pub type UnionFindWithMembers = UnionFindBase<UnionBySize, PathCompression, (), (), (), MemberLink>;
/// Merges owned data automatically. For separate storage use `UnionFind::unite_with`.
pub type MergingUnionFind<T, M> =
    UnionFindBase<UnionBySize, PathCompression, FnMerger<T, M>, (), ()>;
/// Maintains differences between vertices in the same component.
pub type PotentializedUnionFind<P> = UnionFindBase<UnionBySize, PathCompression, (), P, ()>;
/// Undoes successful unions in reverse order.
pub type UndoableUnionFind = UnionFindBase<UnionBySize, (), (), (), Undoable>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::{Invertible, LinearOperation, LogicalLinearOperation, Magma, Unital},
        graph::{Graph, UndirectedSparseGraph},
        num::mint_basic::MInt998244353 as M,
        rand,
        tools::{Xorshift, from_fn, testutil::exhaustive_sequences},
        tree::MixedTree,
    };
    use std::collections::HashSet;

    fn distinct_edges(rng: &mut Xorshift, n: usize, m: usize) -> Vec<(usize, usize)> {
        let mut edges = vec![];
        for x in 0..n {
            for y in 0..n {
                edges.push((x, y));
            }
        }
        rng.shuffle(&mut edges);
        edges.truncate(m);
        edges
    }

    fn dfs(
        g: &UndirectedSparseGraph,
        u: usize,
        vis: &mut [bool],
        f: &mut impl FnMut(usize),
        f2: &mut impl FnMut(usize, usize, usize),
    ) {
        vis[u] = true;
        f(u);
        for a in g.neighbors(u) {
            if !vis[a.to] {
                f2(u, a.to, a.label);
                dfs(g, a.to, vis, f, f2);
            }
        }
    }

    #[test]
    fn test_union_find() {
        const N: usize = 20;
        let mut rng = Xorshift::default();
        for _ in 0..1000 {
            rand!(rng, n: 1..=N, m: 1..=n * n);
            let edges = distinct_edges(&mut rng, n, m);

            macro_rules! test_uf {
                ($union:ty, $find:ty) => {{
                    let mut uf = UnionFindBase::<$union, $find, FnMerger<Vec<usize>, _>, (), ()>::new_with_merger(n, |i| vec![i], |x, y| x.append(y));
                    for &(x, y) in &edges {
                        uf.unite(x, y);
                    }
                    let mut uf = uf.clone();
                    let g = UndirectedSparseGraph::from_edges(n, edges.to_vec());
                    let mut id = vec![!0; n];
                    {
                        let mut vis = vec![false; n];
                        for x in 0..n {
                            if vis[x] {
                                continue;
                            }
                            let mut set = HashSet::new();
                            dfs(
                                &g,
                                x,
                                &mut vis,
                                &mut |x| {
                                    set.insert(x);
                                },
                                &mut |_, _, _| {},
                            );
                            for s in set {
                                id[s] = x;
                            }
                        }
                    }
                    for x in 0..n {
                        for y in 0..n {
                            assert_eq!(id[x] == id[y], uf.same(x, y));
                        }
                        assert_eq!(
                            (0..n).filter(|&y| id[x] == id[y]).collect::<HashSet<_>>(),
                            uf.merge_data(x).iter().cloned().collect()
                        );
                    }
                }};
            }
            test_uf!(UnionBySize, PathCompression);
            test_uf!(UnionByRank, PathCompression);
            test_uf!((), PathCompression);
            test_uf!(UnionBySize, ());
            test_uf!(UnionByRank, ());
            test_uf!((), ());
        }
    }

    #[test]
    fn test_potential_path_compression() {
        let mut rng = Xorshift::default();
        let maps = [
            (0u64, 0u64),
            (0, u64::MAX),
            (u64::MAX, 0),
            (u64::MAX, u64::MAX),
        ];
        let cases = exhaustive_sequences(maps, 0..=4)
            .chain((0..100).map(|_| rng.random_iter((.., ..)).take(32).collect()));
        for edges in cases {
            let mut uf =
                UnionFindBase::<(), PathCompression, (), LogicalLinearOperation<u64>, ()>::new(
                    edges.len() + 1,
                );
            for (node, &edge) in edges.iter().enumerate().rev() {
                uf.unite_noninv(node, node + 1, edge);
            }
            for node in (0..=edges.len()).rev() {
                assert_eq!(uf.find_root(node), 0);
                let (root, potential) = uf.find(node);
                assert_eq!(root, 0);
                for input in [0, u64::MAX] {
                    let expected = edges[..node]
                        .iter()
                        .fold(input, |value, &(mask, xor)| (value & mask) ^ xor);
                    assert_eq!((input & potential.0) ^ potential.1, expected);
                }
                assert_eq!(uf.find(node), (root, potential));
            }
        }
    }

    #[test]
    fn test_potential_union_find() {
        const N: usize = 20;
        let mut rng = Xorshift::default();
        type G = LinearOperation<M>;
        let nonzero = from_fn(|rng| M::new(rng.random(1..M::get_mod())));
        for _ in 0..1000 {
            rand!(rng, n: 1..=N, g: MixedTree(n), p: [(&nonzero, ..); n - 1], k: 0..n);

            macro_rules! test_uf {
                ($union:ty, $find:ty) => {{
                    let mut uf = UnionFindBase::<$union, $find, (), G, ()>::new(n);
                    for (i, &(u, v)) in g.edges.iter().enumerate().take(k) {
                        uf.unite_with(u, v, p[i]);
                    }
                    let mut uf = uf.clone();
                    for x in 0..n {
                        let mut vis = vec![false; n];
                        let mut dp = vec![None; n];
                        dp[x] = Some(G::unit());
                        dfs(&g, x, &mut vis, &mut |_| {}, &mut |u, to, id| {
                            let p = if g.edges[id] == (u, to) {
                                p[id]
                            } else {
                                G::inverse(&p[id])
                            };
                            if id < k {
                                if let Some(d) = dp[u] {
                                    dp[to] = Some(G::operate(&d, &p));
                                }
                            }
                        });
                        for (y, d) in dp.into_iter().enumerate() {
                            assert_eq!(d, uf.difference(x, y));
                        }
                    }
                }};
            }
            test_uf!(UnionBySize, PathCompression);
            test_uf!(UnionByRank, PathCompression);
            test_uf!((), PathCompression);
            test_uf!(UnionBySize, ());
            test_uf!(UnionByRank, ());
            test_uf!((), ());
        }
    }

    #[test]
    fn test_undoable_union_find() {
        const N: usize = 10;
        const M: usize = 200;
        for x in 0..4 {
            for y in 0..4 {
                let mut uf = UndoableUnionFind::new(4);
                uf.unite(0, 1);
                uf.unite(2, 3);
                let changed = uf.unite(x, y);
                assert_eq!(changed, x / 2 != y / 2);
                for query in 0..4 {
                    assert_eq!(uf.size(query), if changed { 4 } else { 2 });
                }
                if changed {
                    uf.undo();
                }
                for query in 0..4 {
                    assert_eq!(uf.same(query, 0), query < 2);
                    assert_eq!(uf.size(query), 2);
                }
                uf.undo();
                assert!(uf.same(0, 1));
                assert!(!uf.same(2, 3));
                assert_eq!(uf.size(2), 1);
                assert_eq!(uf.size(3), 1);
            }
        }
        let mut rng = Xorshift::default();
        for _ in 0..10 {
            rand!(rng, n: 1..=N, m: 1..=M, g: MixedTree(m), p: [(0..n, 0..n); m]);

            macro_rules! test_uf {
                ($union:ty, $find:ty) => {{
                    let uf = UnionFind::new(n);
                    let mut uf2 = UnionFindBase::<$union, $find, (), (), Undoable>::new(n);
                    fn dfs(
                        n: usize,
                        g: &UndirectedSparseGraph,
                        u: usize,
                        vis: &mut [bool],
                        mut uf: UnionFindBase<UnionBySize, PathCompression, (), (), ()>,
                        uf2: &mut UnionFindBase<$union, $find, (), (), Undoable>,
                        p: &[(usize, usize)],
                    ) {
                        vis[u] = true;
                        for x in 0..n {
                            for y in 0..n {
                                assert_eq!(uf.same(x, y), uf2.same(x, y));
                            }
                        }
                        for a in g.neighbors(u) {
                            if !vis[a.to] {
                                let (x, y) = p[a.label];
                                let mut uf = uf.clone();
                                uf.unite(x, y);
                                let merged = uf2.unite(x, y);
                                dfs(n, g, a.to, vis, uf, uf2, p);
                                if merged {
                                    uf2.undo();
                                }
                            }
                        }
                    }
                    for u in 0..m {
                        dfs(n, &g, u, &mut vec![false; m], uf.clone(), &mut uf2, &p);
                    }
                }};
            }
            test_uf!(UnionBySize, ());
            test_uf!(UnionByRank, ());
            test_uf!((), ());
        }
    }

    #[test]
    fn test_members() {
        for rollback in [false, true] {
            let mut rng = Xorshift::default();
            for n in [0, 1, 2, 7, 32, 129] {
                let mut uf = UnionFindBase::<
                    UnionBySize,
                    (),
                    (),
                    LinearOperation<M>,
                    Undoable,
                    MemberLink,
                >::new(n);
                let mut history = Vec::new();
                let mut labels: Vec<_> = (0..n).collect();
                for i in 0..n * 4 {
                    let x = rng.random(0..n);
                    let y = if i % 5 == 0 { x } else { rng.random(0..n) };
                    let (a, b) = (labels[x], labels[y]);
                    if rollback && i % 7 == 6 && !history.is_empty() {
                        assert_eq!(uf.history_len(), history.len());
                        let k = rng.random(0..history.len());
                        uf.rollback(k);
                        labels = history.swap_remove(k);
                        history.truncate(k);
                    } else {
                        let roots = [uf.find_root(x), uf.find_root(y)];
                        let united = uf.unite_with(x, y, (M::from(1u32), M::from(i)));
                        assert_eq!(united.is_some(), a != b);
                        if let Some((parent, child)) = united {
                            assert_eq!(parent, uf.find_root(x));
                            assert_eq!(child, roots[usize::from(parent == roots[0])]);
                            history.push(labels.clone());
                            for id in &mut labels {
                                if *id == b {
                                    *id = a;
                                }
                            }
                        }
                    }
                    for v in 0..n {
                        let mut actual: Vec<_> = uf.members(v).take(n + 1).collect();
                        actual.sort_unstable();
                        assert!(
                            actual
                                .iter()
                                .copied()
                                .eq((0..n).filter(|&w| labels[w] == labels[v]))
                        );
                        assert_eq!(uf.size(v), actual.len());
                        assert_eq!(uf.same(v, x), labels[x] == labels[v]);
                        assert_eq!(labels[uf.find_root(v)], labels[v]);
                    }
                }
                uf.push();
                assert!(uf.members(n).eq([n]));
            }
        }
    }
}
