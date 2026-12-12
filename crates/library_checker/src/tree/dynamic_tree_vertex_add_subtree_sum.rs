use competitive::prelude::*;
use competitive::tree::{
    LinkCutTree, LinkCutTreeSpec, LinkCutTreeSubtreeFold, TopTree, TopTreeSpec,
};

#[codesnip::entry("SubtreeSum")]
struct SubtreeSum;

#[codesnip::entry("SubtreeSumLinkCutTree", include("SubtreeSum", "LinkCutTree"))]
struct SubtreeSumData {
    value: u64,
    virtual_sum: u64,
    sum: u64,
}

#[codesnip::entry("SubtreeSumLinkCutTree")]
impl LinkCutTreeSpec for SubtreeSum {
    type Value = u64;
    type Data = SubtreeSumData;

    const ROOT_TO_NODE_TOP_DOWN: bool = false;

    fn new(value: Self::Value) -> Self::Data {
        SubtreeSumData {
            value,
            virtual_sum: 0,
            sum: value,
        }
    }

    fn value(data: &Self::Data) -> &Self::Value {
        &data.value
    }

    fn value_mut(data: &mut Self::Data) -> &mut Self::Value {
        &mut data.value
    }

    fn bottom_up(data: &mut Self::Data, children: [Option<&Self::Data>; 2]) {
        data.sum = data.value
            + data.virtual_sum
            + children
                .into_iter()
                .flatten()
                .map(|child| child.sum)
                .sum::<u64>();
    }

    fn reverse(_data: &mut Self::Data) {}

    fn attach_virtual(parent: &mut Self::Data, child: &mut Self::Data) {
        parent.virtual_sum += child.sum;
    }

    fn detach_virtual(parent: &mut Self::Data, child: &mut Self::Data) {
        parent.virtual_sum -= child.sum;
    }
}

#[codesnip::entry("SubtreeSumLinkCutTree")]
impl LinkCutTreeSubtreeFold for SubtreeSum {
    type Subtree = u64;

    fn fold_subtree(data: &Self::Data) -> Self::Subtree {
        data.sum
    }
}

#[codesnip::entry("SubtreeSumTopTree", include("SubtreeSum", "TopTree"))]
impl TopTreeSpec for SubtreeSum {
    type Info = u64;
    type Point = (u64, u64);
    type Path = (u64, u64, u64);

    fn vertex(info: &Self::Info) -> Self::Path {
        (*info, 1, *info)
    }

    fn add_vertex(point: &Self::Point, info: &Self::Info) -> Self::Path {
        (point.0 + *info, point.1 + 1, *info)
    }

    fn add_edge(path: &Self::Path) -> Self::Point {
        (path.0, path.1)
    }

    fn rake(left: &Self::Point, right: &Self::Point) -> Self::Point {
        (left.0 + right.0, left.1 + right.1)
    }

    fn compress(left: &Self::Path, right: &Self::Path) -> Self::Path {
        (left.0 + right.0, left.1 + right.1, left.2 + right.2)
    }

    fn reverse(_path: &mut Self::Path) {}
}

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 2> {
        0 => Relink { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999>, w: BoundedInt<usize, 199_999>, x: BoundedInt<usize, 199_999> }
        1 => Add { p: BoundedInt<usize, 199_999>, x: BoundedInt<u64, 1_000_000_000> }
        2 => Sum { v: BoundedInt<usize, 199_999>, p: BoundedInt<usize, 199_999> }
    }
}

#[verify::library_checker(
    "dynamic_tree_vertex_add_subtree_sum",
    include("Query", "SubtreeSumLinkCutTree")
)]
pub fn dynamic_tree_vertex_add_subtree_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u64, 1_000_000_000>; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); n - 1]);
    let mut tree = LinkCutTree::<SubtreeSum>::from_edges(a, &edges);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => {
                tree.cut(u, v);
                tree.link(w, x);
            }
            Query::Add { p, x } => tree.modify(p, |value| *value + x),
            Query::Sum { v, p } => {
                pp!(tree.fold_subtree(v, p));
            }
        }
    }
}

#[verify::library_checker(
    "dynamic_tree_vertex_add_subtree_sum",
    include("Query", "SubtreeSumTopTree")
)]
pub fn dynamic_tree_vertex_add_subtree_sum_top_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, a: [BoundedInt<u64, 1_000_000_000>; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); n - 1]);
    let mut tree = TopTree::<SubtreeSum>::from_edges(a, &edges);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => {
                tree.cut(u, v);
                tree.link(w, x);
            }
            Query::Add { p, x } => tree.modify(p, |value| *value + x),
            Query::Sum { v, p } => {
                pp!(tree.fold_subtree(v, p).0);
            }
        }
    }
}
