use competitive::prelude::*;
use competitive::{
    algebra::{Associative, Magma, Unital},
    graph::TreeGraphScanner,
    num::{One, Zero, mint_basic::MInt998244353 as M},
    tree::MonoidCluster,
};

#[codesnip::entry("Dp", include("MInt", "StaticTopTree"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Point {
    sum: M,
    cnt: u32,
}

#[codesnip::entry("Dp")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Path {
    a: M,
    b: M,
    sum: M,
    cnt: u32,
}

#[codesnip::entry("Dp")]
struct PointMonoid;
#[codesnip::entry("Dp")]
impl Magma for PointMonoid {
    type T = Point;
    fn operate(x: &Self::T, y: &Self::T) -> Self::T {
        Point {
            sum: x.sum + y.sum,
            cnt: x.cnt + y.cnt,
        }
    }
}
#[codesnip::entry("Dp")]
impl Unital for PointMonoid {
    fn unit() -> Self::T {
        Point {
            sum: M::zero(),
            cnt: 0,
        }
    }
}
#[codesnip::entry("Dp")]
impl Associative for PointMonoid {}

#[codesnip::entry("Dp")]
struct PathMonoid;
#[codesnip::entry("Dp")]
impl Magma for PathMonoid {
    type T = Path;
    fn operate(x: &Self::T, y: &Self::T) -> Self::T {
        Path {
            a: x.a * y.a,
            b: x.b + x.a * y.b,
            sum: x.sum + x.a * y.sum + x.b * M::new_unchecked(y.cnt),
            cnt: x.cnt + y.cnt,
        }
    }
}
#[codesnip::entry("Dp")]
impl Unital for PathMonoid {
    fn unit() -> Self::T {
        Path {
            a: M::one(),
            b: M::zero(),
            sum: M::zero(),
            cnt: 0,
        }
    }
}
impl Associative for PathMonoid {}

#[codesnip::entry("Dp")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PathPair {
    forward: Path,
    reverse: Path,
}

#[codesnip::entry("Dp")]
struct PathPairMonoid;
#[codesnip::entry("Dp")]
impl Magma for PathPairMonoid {
    type T = PathPair;
    fn operate(x: &Self::T, y: &Self::T) -> Self::T {
        PathPair {
            forward: PathMonoid::operate(&x.forward, &y.forward),
            reverse: PathMonoid::operate(&y.reverse, &x.reverse),
        }
    }
}
#[codesnip::entry("Dp")]
impl Unital for PathPairMonoid {
    fn unit() -> Self::T {
        PathPair {
            forward: PathMonoid::unit(),
            reverse: PathMonoid::unit(),
        }
    }
}
#[codesnip::entry("Dp")]
impl Associative for PathPairMonoid {}

#[codesnip::entry("Dp")]
struct Dp;

#[codesnip::entry("Dp")]
impl MonoidCluster for Dp {
    type Vertex = M;
    type Edge = (M, M);
    type PointMonoid = PointMonoid;
    type PathMonoid = PathPairMonoid;

    fn add_vertex(point: &Point, vertex: &M, parent_edge: Option<&(M, M)>) -> PathPair {
        let cnt = point.cnt + 1;
        let subtotal = point.sum + *vertex;
        let (a, b) = parent_edge.copied().unwrap_or((M::one(), M::zero()));
        PathPair {
            forward: Path {
                a,
                b,
                sum: a * subtotal + b * M::new_unchecked(cnt),
                cnt,
            },
            reverse: Path {
                a,
                b,
                sum: subtotal,
                cnt,
            },
        }
    }

    fn add_edge(path: &PathPair) -> Point {
        Point {
            sum: path.forward.sum,
            cnt: path.forward.cnt,
        }
    }
}

#[codesnip::entry("Query", include("MInt"))]
competitive::define_enum_scan! {
    enum Query: BoundedInt<usize, 1> {
        0 => SetVertex { v: BoundedInt<usize, 199_999>, x: M, r: BoundedInt<usize, 199_999> }
        1 => SetEdge { e: BoundedInt<usize, 199_998>, a: M, b: M, r: BoundedInt<usize, 199_999> }
    }
}

#[verify::library_checker("point_set_tree_path_composite_sum", include("Dp", "Query"))]
pub fn point_set_tree_path_composite_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n,
        q,
        value: [M; n],
        (graph, edges): @TreeGraphScanner::<BoundedInt<usize, 199_999>, (M, M)>::new(n));

    let top_tree = graph.static_top_tree(0);
    let mut dp = top_tree.dp::<Dp>(value, edges);

    for _ in 0..q {
        sc!(query: Query);
        match query {
            Query::SetVertex { v, x, r } => {
                dp.set_vertex(v, x);
                pp!(dp.fold_path(r).reverse.sum);
            }
            Query::SetEdge { e, a, b, r } => {
                dp.set_edge(e, (a, b));
                pp!(dp.fold_path(r).reverse.sum);
            }
        }
    }
}
