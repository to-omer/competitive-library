//! tree algorithms

use crate::{
    algebra::{
        AbelianGroup, Invertible, LazyMapAct, LazyMapMonoid, LazyMapMonoidWithKeyAct, Magma,
        MapAgg, Monoid, ReversibleMapMonoid, Unital,
    },
    algorithm::CartesianTree,
    data_structure::{
        Allocator, MemoryPool, RangeMinimumQuery, UnionFind, avl_rope, binary_search_tree,
        splay_operations,
    },
    graph::{Graph, UndirectedSparseGraph},
    math::{Convolve998244353, ConvolveSteps, U64Convolve},
    num::MInt,
    tools::{MarkedScan, RandomSpec, Scan, ScanSource, Xorshift, prefetch_block},
};

#[codesnip::entry("CentroidDecomposition")]
pub use self::centroid_decomposition::{CentroidBranch, CentroidDecomposition};
#[codesnip::entry("common_interval_decomposition")]
pub use self::common_interval_decomposition::{
    CommonInterval, CommonIntervalKind, common_interval_decomposition,
};
#[codesnip::entry("contour_query")]
pub use self::contour_query::{
    ContourAddQuery, ContourFoldQuery, ContourQueryPointAdd, ContourQueryRange,
};
#[codesnip::entry("EulerTour")]
pub use self::euler_tour::LowestCommonAncestor;
#[codesnip::entry("tree_generator")]
pub use self::generator::*;
#[codesnip::entry("HeavyLightDecomposition")]
pub use self::heavy_light_decomposition::{HeavyLightDecomposition, HeavyLightPathFold};
#[codesnip::entry("TreeJump")]
pub use self::jump::TreeJump;
#[codesnip::entry("LevelAncestor")]
pub use self::level_ancestor::LevelAncestor;
#[codesnip::entry("LinkCutTree")]
pub use self::link_cut_tree::{
    LinkCutTree, LinkCutTreePathFold, LinkCutTreePathSize, LinkCutTreePathUpdate, LinkCutTreeSpec,
    LinkCutTreeSubtreeFold, LinkCutTreeSubtreeUpdate, PathFoldLinkCutTree, PathLinkCutTree,
};
#[codesnip::entry("OfflineDynamicForestComponentFold")]
pub use self::offline_dynamic_forest_component_fold::OfflineDynamicForestComponentFold;
#[codesnip::entry("OfflineDynamicTreePathFold")]
pub use self::offline_dynamic_tree_path_fold::OfflineDynamicTreePathFold;
pub use self::rerooting::ReRooting;
#[codesnip::entry("StaticTopTree")]
pub use self::static_top_tree::{Cluster, StaticTopTree, StaticTopTreeDp};
#[codesnip::entry("TopTree")]
pub use self::top_tree::{NoTopTreeAction, TopTree, TopTreeAction, TopTreeSpec};
pub use self::tree_center::*;
pub use self::tree_hash::TreeHasher;
#[codesnip::entry("XorLinkedRootedTree")]
pub use self::xor_linked_tree::*;

#[codesnip::entry("CentroidDecomposition", include("XorLinkedRootedTree"))]
mod centroid_decomposition;
#[codesnip::entry("common_interval_decomposition")]
mod common_interval_decomposition;
#[codesnip::entry("contour_query", include("XorLinkedRootedTree", "algebra"))]
mod contour_query;
mod depth;
#[codesnip::entry(
    "distance_frequencies",
    include("SparseGraph", "NumberTheoreticTransform")
)]
mod distance_frequencies;
#[codesnip::entry("EulerTour", include("RangeMinimumQuery", "SparseGraph", "tree_order"))]
mod euler_tour;
#[codesnip::entry("tree_generator", include("SparseGraph", "random_generator"))]
mod generator;
#[codesnip::entry(
    "HeavyLightDecomposition",
    include("algebra", "SparseGraph", "CartesianTree")
)]
mod heavy_light_decomposition;
#[codesnip::entry("TreeJump")]
mod jump;
#[codesnip::entry("LevelAncestor", include("SparseGraph"))]
mod level_ancestor;
#[codesnip::entry("LinkCutTree", include("_splay_operations"))]
mod link_cut_tree;
#[codesnip::entry(
    "OfflineDynamicForestComponentFold",
    include("LazyMapMonoid", "UnionFind", "avx_helper")
)]
mod offline_dynamic_forest_component_fold;
#[codesnip::entry(
    "OfflineDynamicTreePathFold",
    include("LinkCutTree", "_avl_rope", "avx_helper")
)]
mod offline_dynamic_tree_path_fold;
mod rerooting;
#[codesnip::entry("StaticTopTree", include("XorLinkedRootedTree"))]
mod static_top_tree;
#[codesnip::entry("TopTree", include("_splay_operations", "Allocator", "algebra"))]
mod top_tree;
mod tree_center;
#[codesnip::entry("tree_centroid", include("SparseGraph"))]
mod tree_centroid;
mod tree_dp;
mod tree_hash;
#[cfg_attr(
    nightly,
    codesnip::entry("tree_mo_algorithm", include("EulerTour", "mo_algorithm"))
)]
mod tree_mo_algorithm;
mod tree_order;
#[codesnip::entry("XorLinkedRootedTree", include("scanner"))]
mod xor_linked_tree;
