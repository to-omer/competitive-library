#[codesnip::entry("angle")]
pub use self::angle::{
    angle_intersection, directed_edges_by_angle, max_collinear_count, max_squared_norm_subset_sum,
    projection_order_swaps,
};
#[codesnip::entry("Approx")]
pub use self::approx::{Approx, ApproxOrd};
#[codesnip::entry("area_of_union_of_rectangles")]
pub use self::area_of_union_of_rectangles::area_of_union_of_rectangles;
#[codesnip::entry("Ccw")]
pub use self::ccw::{Ccw, Ccwable};
#[codesnip::entry("Circle")]
pub use self::circle::{Circle, CircleRelation};
#[codesnip::entry("Circle")]
pub use self::circle_set::{CircleArc, area_of_union_of_circles, circle_convex_hull};
#[codesnip::entry("closest_pair")]
pub use self::closest_pair::closest_pair;
#[codesnip::entry("closest_pair_3d")]
pub use self::closest_pair_3d::closest_pair_3d;
#[codesnip::entry("closest_pair_integer")]
pub use self::closest_pair_integer::closest_pair_integer;
#[codesnip::entry("ConvexHull")]
pub use self::convex_hull::{
    ConvexHull, convex_hull_boundary, lower_integer_hull, minimum_slope_sum,
};
#[codesnip::entry("ConvexHull3D")]
pub use self::convex_hull_3d::ConvexHull3D;
#[codesnip::entry("convex_layers")]
pub use self::convex_layers::convex_layers;
#[codesnip::entry("TrianglePointCounter")]
pub use self::count_points_in_triangle::TrianglePointCounter;
#[codesnip::entry("DelaunayTriangulation")]
pub use self::delaunay::{DelaunayTriangulation, euclidean_mst};
#[codesnip::entry("DynamicConvexHull")]
pub use self::dynamic_convex_hull::DynamicConvexHull;
#[codesnip::entry("furthest_pair")]
pub use self::furthest_pair::furthest_pair;
#[codesnip::entry("half_plane")]
pub use self::half_plane::{HalfPlaneBoundary, HalfPlanePolygon, intersect_half_planes};
#[codesnip::entry("IncrementalConvexHull")]
pub use self::incremental_convex_hull::IncrementalConvexHull;
#[codesnip::entry("intersecting_segment_pairs")]
pub use self::intersecting_segment_pairs::intersecting_segment_pairs;
#[codesnip::entry("lattice_point_sums")]
pub use self::lattice_point_sums::lattice_point_sums;
#[codesnip::entry("Line")]
pub use self::line::{Line, LineSegment};
#[codesnip::entry("lower_lattice_hull")]
pub use self::lower_lattice_hull::lower_lattice_hull;
#[codesnip::entry("manhattan_nearest_neighbors")]
pub use self::manhattan::manhattan_nearest_neighbors;
#[codesnip::entry("manhattan_mst")]
pub use self::manhattan_mst::manhattan_mst;
#[codesnip::entry("max_points_in_disk")]
pub use self::max_points_in_disk::{max_points_in_disk, max_points_in_disk_integer};
#[codesnip::entry("Circle")]
pub use self::minimum_enclosing_circle::MinimumEnclosingCircle;
#[codesnip::entry("orthogonal_intersections")]
pub use self::orthogonal_intersections::count_orthogonal_intersections;
#[codesnip::entry("planar")]
pub use self::planar::{PlanarLocation, PointLocation};
#[codesnip::entry("PlanarFaces")]
pub use self::planar_faces::PlanarFaces;
#[codesnip::entry("polygon")]
pub use self::polygon::{Containment, Polygon, area_of_union_of_polygons, split_polygon_indices};
#[codesnip::entry("range_closest_pair")]
pub use self::range_closest_pair::closest_pairs_in_ranges;
#[codesnip::entry("rectangle")]
pub use self::rectangle::{
    OriginRectangleUnion, interval_union_length, origin_cuboid_union_volume, rectangle_fits,
};
#[codesnip::entry("Point3D")]
pub use self::space::{Line3D, Plane3D, Point3D};
#[codesnip::entry("StaticRectangleAddRectangleSum")]
pub use self::static_rectangle_add_rectangle_sum::StaticRectangleAddRectangleSum;
#[codesnip::entry("triangle")]
pub use self::triangle::Triangle;
use crate::{
    algebra::{
        AdditiveOperation, ArrayOperation, Associative, EmptyAggActLazy, ExpBits, Invertible,
        Magma, MaxOperation, MinOperation, Monoid, Ring, SemiRing, Unital,
    },
    algorithm::{RadixSortKey, SliceSortExt, smawk},
    data_structure::{
        BinaryIndexedTree, ImplicitAvlTree, PersistentSegmentTree, PersistentSegmentTreeVersion,
        SimdKey, StaticSearch, UnionFind,
    },
    math::floor_monoid_product,
    num::{BinaryRepr, Bounded, Complex, Float, IntBase, One, Signed, Unsigned, WithEpsilon, Zero},
    tools::{TotalOrd, Xorshift, prefetch_block},
};
#[codesnip::entry("all_furthest_neighbors", include("polygon", "smawk"))]
mod all_furthest_neighbors;
#[codesnip::entry("angle", include("Complex", "Approx"))]
mod angle;
#[codesnip::entry("Approx", include("float"))]
mod approx;
#[codesnip::entry(
    "area_of_union_of_rectangles",
    include("integer", "sort", "avx_helper")
)]
mod area_of_union_of_rectangles;
#[codesnip::entry("Ccw", include("Approx", "Complex"))]
mod ccw;
#[codesnip::entry("Circle", include("Line", "Xorshift"))]
mod circle;
#[codesnip::entry("Circle")]
mod circle_set;
#[codesnip::entry("closest_pair", include("Complex", "TotalOrd"))]
mod closest_pair;
#[codesnip::entry("closest_pair_3d", include("Point3D", "integer", "Xorshift"))]
mod closest_pair_3d;
#[codesnip::entry(
    "closest_pair_integer",
    include("Complex", "integer", "Xorshift", "sort")
)]
mod closest_pair_integer;
#[codesnip::entry("ConvexHull", include("polygon", "TotalOrd", "integer"))]
mod convex_hull;
#[codesnip::entry("ConvexHull3D", include("integer", "Point3D", "Xorshift"))]
mod convex_hull_3d;
#[codesnip::entry("convex_layers", include("Complex"))]
mod convex_layers;
#[codesnip::entry("TrianglePointCounter", include("Complex"))]
mod count_points_in_triangle;
#[codesnip::entry("DelaunayTriangulation", include("Complex", "UnionFind"))]
mod delaunay;
#[codesnip::entry("DynamicConvexHull", include("Complex"))]
mod dynamic_convex_hull;
#[codesnip::entry("furthest_pair", include("ConvexHull", "sort"))]
mod furthest_pair;
#[codesnip::entry("half_plane", include("polygon", "TotalOrd"))]
mod half_plane;
#[codesnip::entry("IncrementalConvexHull", include("polygon"))]
mod incremental_convex_hull;
#[codesnip::entry("intersecting_segment_pairs", include("Line", "ImplicitAvlTree"))]
mod intersecting_segment_pairs;
#[codesnip::entry("lattice_point_counts", include("polygon", "integer"))]
mod lattice_point_counts;
#[codesnip::entry("lattice_point_sums", include("integer", "floor_sum"))]
mod lattice_point_sums;
#[codesnip::entry("Line", include("Ccw"))]
mod line;
#[codesnip::entry("lower_lattice_hull", include("Complex", "integer"))]
mod lower_lattice_hull;
#[codesnip::entry(
    "manhattan_nearest_neighbors",
    include("Complex", "BinaryIndexedTree", "MinOperation")
)]
mod manhattan;
#[codesnip::entry(
    "manhattan_mst",
    include("Complex", "BinaryIndexedTree", "MinOperation", "UnionFind", "sort")
)]
mod manhattan_mst;
#[codesnip::entry("manhattan_path", include("Complex", "integer"))]
mod manhattan_path;
#[codesnip::entry("max_points_in_disk", include("Ccw", "integer"))]
mod max_points_in_disk;
#[codesnip::entry("Circle")]
mod minimum_enclosing_circle;
#[codesnip::entry("normalized_key", include("Line", "integer"))]
mod normalized_key;
#[codesnip::entry(
    "orthogonal_intersections",
    include("Line", "BinaryIndexedTree", "AdditiveOperation")
)]
mod orthogonal_intersections;
#[codesnip::entry(
    "planar",
    include("polygon", "PlanarFaces", "PersistentSegmentTree", "MaxOperation")
)]
mod planar;
#[codesnip::entry("PlanarFaces", include("Ccw"))]
mod planar_faces;
#[codesnip::entry("polygon", include("Line"))]
mod polygon;
#[codesnip::entry(
    "range_closest_pair",
    include("Complex", "integer", "BinaryIndexedTree", "MinOperation")
)]
mod range_closest_pair;
#[codesnip::entry("rectangle", include("Approx", "TotalOrd"))]
mod rectangle;
#[codesnip::entry("Point3D", include("Approx"))]
mod space;
#[codesnip::entry(
    "StaticRectangleAddRectangleSum",
    include("BinaryIndexedTree", "StaticSearch", "sort", "ring", "ArrayOperation")
)]
mod static_rectangle_add_rectangle_sum;
#[codesnip::entry("tangent_to_three", include("Circle", "Point3D"))]
mod tangent_to_three;
#[codesnip::entry("triangle", include("Circle"))]
mod triangle;
