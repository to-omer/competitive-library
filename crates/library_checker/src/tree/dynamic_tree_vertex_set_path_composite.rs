use competitive::prelude::*;
use competitive::{
    algebra::{
        Associative, LinearOperation, Magma, MapAgg, MapMonoid, ReversibleMapMonoid, Unital,
    },
    num::mint_basic::MInt998244353 as M,
    tree::{OfflineDynamicTreePathFold, PathFoldLinkCutTree, TopTree, TopTreeSpec},
};

#[codesnip::entry("Affine", include("MInt"))]
type Affine = (M, M);

#[codesnip::entry("BidirectionalAffine", include("Affine", "LinearOperation"))]
struct BidirectionalAffine;

#[codesnip::entry("BidirectionalAffine")]
impl Magma for BidirectionalAffine {
    // Both directions have the same multiplier. Only the constant terms differ.
    type T = (Affine, M);

    fn operate(&(left, left_rev): &Self::T, &(right, right_rev): &Self::T) -> Self::T {
        (
            LinearOperation::operate(&left, &right),
            left.0 * right_rev + left_rev,
        )
    }
}

#[codesnip::entry("BidirectionalAffineMonoid", include("BidirectionalAffine"))]
impl Unital for BidirectionalAffine {
    fn unit() -> Self::T {
        let unit = LinearOperation::unit();
        (unit, unit.1)
    }
}

#[codesnip::entry("BidirectionalAffineMonoid")]
impl Associative for BidirectionalAffine {}

#[codesnip::entry("PathComposite")]
struct PathComposite;

#[codesnip::entry(
    "PathCompositeLinkCutTree",
    include("PathComposite", "BidirectionalAffineMonoid", "LinkCutTree")
)]
impl MapMonoid for PathComposite {
    type Key = Affine;
    type AggMonoid = BidirectionalAffine;
    fn single_agg(key: &Self::Key) -> MapAgg<Self> {
        (*key, key.1)
    }
}
#[codesnip::entry("PathCompositeLinkCutTree")]
impl ReversibleMapMonoid for PathComposite {
    fn toggle(((_, forward), backward): &mut MapAgg<Self>) {
        std::mem::swap(forward, backward);
    }
}

#[codesnip::entry(
    "PathCompositeTopTree",
    include("PathComposite", "BidirectionalAffine", "TopTree")
)]
impl TopTreeSpec for PathComposite {
    type Info = Affine;
    type Point = ();
    type Path = (Affine, M);

    fn vertex(info: &Self::Info) -> Self::Path {
        (*info, info.1)
    }

    fn add_vertex(_point: &Self::Point, info: &Self::Info) -> Self::Path {
        Self::vertex(info)
    }

    fn add_edge(_path: &Self::Path) -> Self::Point {}

    fn rake(_left: &Self::Point, _right: &Self::Point) -> Self::Point {}

    fn compress(left: &Self::Path, right: &Self::Path) -> Self::Path {
        BidirectionalAffine::operate(left, right)
    }

    fn reverse(((_, forward), backward): &mut Self::Path) {
        std::mem::swap(forward, backward);
    }
}

#[codesnip::entry("Query", include("Affine"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 2> {
        0 => Relink { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999>, w: BoundedInt<usize, 199_999>, x: BoundedInt<usize, 199_999> }
        1 => Set { p: BoundedInt<usize, 199_999>, cd: Affine }
        2 => Apply { u: BoundedInt<usize, 199_999>, v: BoundedInt<usize, 199_999>, x: M }
    }
}

#[verify::library_checker(
    "dynamic_tree_vertex_set_path_composite",
    include("PathCompositeLinkCutTree", "Query"),
    huge_pages
)]
pub fn dynamic_tree_vertex_set_path_composite(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, ab: [Affine; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); n - 1]);
    let mut tree = PathFoldLinkCutTree::<PathComposite>::from_edges(ab, &edges);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => tree.relink(u, v, w, x),
            Query::Set { p, cd } => tree.set(p, cd),
            Query::Apply { u, v, x } => {
                pp!(LinearOperation::apply(&tree.fold_path(u, v).0, &x));
            }
        }
    }
}

#[verify::library_checker(
    "dynamic_tree_vertex_set_path_composite",
    include("PathCompositeTopTree", "Query"),
    huge_pages
)]
pub fn dynamic_tree_vertex_set_path_composite_top_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, ab: [Affine; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); n - 1]);
    let mut tree = TopTree::<PathComposite>::from_edges(ab, &edges);
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => {
                tree.cut(u, v);
                tree.link(w, x);
            }
            Query::Set { p, cd } => tree.set(p, cd),
            Query::Apply { u, v, x } => {
                pp!(LinearOperation::apply(&tree.fold_path(u, v).0, &x));
            }
        }
    }
}

#[verify::library_checker(
    "dynamic_tree_vertex_set_path_composite",
    include("OfflineDynamicTreePathFold", "PathCompositeLinkCutTree", "Query"),
    huge_pages
)]
pub fn dynamic_tree_vertex_set_path_composite_offline(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, ab: [Affine; n], edges: [(BoundedInt<usize, 199_999>, BoundedInt<usize, 199_999>); iter n - 1]);
    let mut tree = OfflineDynamicTreePathFold::<PathComposite>::from_edges(ab, edges);
    let mut inputs = Vec::new();
    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::Relink { u, v, w, x } => tree.relink(u, v, w, x),
            Query::Set { p, cd } => tree.set(p, cd),
            Query::Apply { u, v, x } => {
                tree.push_fold_path(u, v);
                inputs.push(x);
            }
        }
    }
    for ((f, _), x) in tree.solve().into_iter().zip(inputs) {
        pp!(LinearOperation::apply(&f, &x));
    }
}
