//! tree algorithms

use crate::{
    algebra::{
        AbelianGroup, AbelianMonoid, AdditiveOperation, Associative, Commutative, Invertible,
        LazyMapAct, LazyMapMonoid, LazyMapMonoidWithKeyAct, Magma, MapAgg, Monoid, MonoidAct,
        ReversibleMapMonoid, SemiGroup, Unital,
    },
    algorithm::{CartesianTree, SliceSortExt, previous_occurrences},
    data_structure::{
        Allocator, BinaryIndexedTree, BitSet, DaryBitSet, DaryDualKernel, DaryDualSegmentTree,
        DarySegmentGroup, DarySegmentTree, DualSegmentTree, MemoryPool, RangeMinimumQuery,
        SimdBinaryIndexedTree, SimdFenwickGroup, UnionFind, avl_rope, binary_search_tree,
        splay_operations,
    },
    graph::{
        EdgeListGraph, Graph, SparseGraph, SparseGraphConstruction, UndirectedEdgeListGraphScanner,
        UndirectedSparseGraph,
    },
    math::{Convolve998244353, ConvolveSteps, U64Convolve},
    num::{MInt, Zero},
    tools::{MarkedScan, RandomSpec, Scan, ScanSource, Xorshift, prefetch_block},
};

#[codesnip::entry("AuxiliaryTree")]
pub use self::auxiliary_tree::AuxiliaryTree;
#[codesnip::entry("BfsNumbering")]
pub use self::bfs_numbering::BfsNumbering;
#[codesnip::entry("BracketTree")]
pub use self::bracket_tree::BracketTree;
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
#[codesnip::entry("DfsPreorder")]
pub use self::dfs_preorder::DfsPreorder;
#[codesnip::entry("DiameterCluster")]
pub use self::diameter_cluster::DiameterCluster;
#[codesnip::entry("DistanceSumCluster")]
pub use self::distance_sum_cluster::DistanceSumCluster;
#[codesnip::entry("DynamicAuxiliaryTree")]
pub use self::dynamic_auxiliary_tree::DynamicAuxiliaryTree;
#[codesnip::entry("EulerTour")]
pub use self::euler_tour::LowestCommonAncestor;
#[codesnip::entry("tree_generator")]
pub use self::generator::*;
#[codesnip::entry("HeavyLightDecomposition")]
pub use self::heavy_light_decomposition::{HeavyLightDecomposition, HeavyLightPathFold};
#[codesnip::entry("HeavyLightPathUpdate")]
pub use self::heavy_light_path_update::{HeavyLightPathUpdate, HeavyLightPathUpdateBackend};
#[codesnip::entry("inclusion_tree")]
pub use self::inclusion_tree::inclusion_tree;
#[codesnip::entry("IncrementalCentroid")]
pub use self::incremental_centroid::IncrementalCentroid;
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
#[codesnip::entry("prufer_code")]
pub use self::prufer_code::prufer_edges;
#[codesnip::entry("ReRooting")]
pub use self::rerooting::ReRooting;
#[codesnip::entry("RootedTree")]
pub use self::rooted_tree::{RootedTree, TreeEdge};
#[codesnip::entry("RootedTreeScanner")]
pub use self::rooted_tree_scanner::RootedTreeScanner;
#[codesnip::entry("StaticTopTree")]
pub use self::static_top_tree::{Cluster, StaticTopTree, StaticTopTreeDp};
#[codesnip::entry("SubtreeDiameter")]
pub use self::subtree_diameter::SubtreeDiameter;
#[codesnip::entry("TopTree")]
pub use self::top_tree::{NoTopTreeAction, TopTree, TopTreeAction, TopTreeSpec};
#[codesnip::entry("tree_center")]
pub use self::tree_center::TreeCenter;
#[codesnip::entry("tree_hash")]
pub use self::tree_hash::TreeHasher;
#[codesnip::entry("TreePathFold")]
pub use self::tree_path_fold::{TreePathFold, TreePathFoldQuery};
#[codesnip::entry("TreePathIndex")]
pub use self::tree_path_index::TreePathIndex;
#[codesnip::entry("TreePathPointAdd")]
pub use self::tree_path_point_add::{TreePathPointAdd, TreePathPointAddQuery};
#[codesnip::entry("TreePathUpdate")]
pub use self::tree_path_update::TreePathUpdate;
#[codesnip::entry("VertexSetDiameter")]
pub use self::vertex_set_diameter::VertexSetDiameter;

#[codesnip::entry("AuxiliaryTree", include("EulerTour", "sort"))]
mod auxiliary_tree;
#[codesnip::entry("BfsNumbering", include("DfsPreorder"))]
mod bfs_numbering;
#[codesnip::entry("BracketTree", include("RootedTree"))]
mod bracket_tree;
#[codesnip::entry("CentroidDecomposition", include("RootedTree"))]
mod centroid_decomposition;
#[codesnip::entry("common_interval_decomposition")]
mod common_interval_decomposition;
#[codesnip::entry("contour_query", include("RootedTree"))]
mod contour_query;
#[codesnip::entry("DfsPreorder", include("RootedTree", "avx_helper"))]
mod dfs_preorder;
#[codesnip::entry("DiameterCluster", include("StaticTopTree", "zero_one"))]
mod diameter_cluster;
#[codesnip::entry(
    "distance_frequencies",
    include("SparseGraph", "NumberTheoreticTransform")
)]
mod distance_frequencies;
#[codesnip::entry("DistanceSumCluster", include("StaticTopTree", "zero_one"))]
mod distance_sum_cluster;
#[codesnip::entry("DynamicAuxiliaryTree", include("EulerTour", "DaryBitSet"))]
mod dynamic_auxiliary_tree;
#[codesnip::entry("EulerTour", include("RangeMinimumQuery", "RootedTree"))]
mod euler_tour;
#[codesnip::entry(
    "tree_generator",
    include("SparseGraph", "random_generator", "prufer_code")
)]
mod generator;
#[codesnip::entry("HeavyLightDecomposition", include("CartesianTree", "RootedTree"))]
mod heavy_light_decomposition;
#[codesnip::entry("HeavyLightPathUpdate", include("HeavyLightDecomposition"))]
mod heavy_light_path_update;
#[codesnip::entry(when("HeavyLightPathUpdate", "DaryDualSegmentTree"))]
mod heavy_light_path_update_dary_dual_segment_tree;
#[codesnip::entry(when("HeavyLightPathUpdate", "DualSegmentTree"))]
mod heavy_light_path_update_dual_segment_tree;
#[codesnip::entry("inclusion_tree", include("RootedTree"))]
mod inclusion_tree;
#[codesnip::entry(
    "IncrementalCentroid",
    include("HeavyLightDecomposition", "BinaryIndexedTree", "AdditiveOperation")
)]
mod incremental_centroid;
#[codesnip::entry("TreeJump", include("RootedTree"))]
mod jump;
#[codesnip::entry("LevelAncestor", include("RootedTree"))]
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
#[codesnip::entry("optimal_product", include("RootedTree"))]
mod optimal_product;
#[codesnip::entry("prufer_code", include("EdgeListGraph"))]
mod prufer_code;
#[codesnip::entry("ReRooting", include("RootedTree"))]
mod rerooting;
#[codesnip::entry("_rerooting_subtree", when("ReRooting", "HeavyLightDecomposition"))]
mod rerooting_subtree;
#[codesnip::entry("RootedTree", include("EdgeListGraph", "algebra"))]
mod rooted_tree;
#[codesnip::entry("RootedTreeScanner", when("RootedTree", "scanner"))]
mod rooted_tree_scanner;
#[codesnip::entry(when("RootedTree", "SparseGraph"))]
mod rooted_tree_sparse_graph;
#[codesnip::entry("StaticTopTree", include("RootedTree"))]
mod static_top_tree;
#[codesnip::entry(
    "subtree_count_distinct",
    include("RootedTree", "previous_occurrences")
)]
mod subtree_count_distinct;
#[codesnip::entry("SubtreeDiameter", include("ReRooting", "zero_one"))]
mod subtree_diameter;
#[codesnip::entry("TopTree", include("_splay_operations", "Allocator", "algebra"))]
mod top_tree;
#[codesnip::entry("tree_center", include("RootedTree"))]
mod tree_center;
#[codesnip::entry("tree_diameter", include("RootedTree", "zero_one"))]
mod tree_diameter;
#[codesnip::entry("tree_hash", include("Xorshift", "ReRooting"))]
mod tree_hash;
#[codesnip::entry("tree_isomorphism", include("RootedTree"))]
mod tree_isomorphism;
#[cfg_attr(
    nightly,
    codesnip::entry("tree_mo_algorithm", include("EulerTour", "mo_algorithm"))
)]
mod tree_mo_algorithm;
#[codesnip::entry("TreePathFold", include("TreePathIndex", "DarySegmentTree"))]
mod tree_path_fold;
#[codesnip::entry("TreePathIndex", include("DfsPreorder", "RangeMinimumQuery"))]
mod tree_path_index;
#[codesnip::entry(
    "TreePathPointAdd",
    include("TreePathIndex", "SimdBinaryIndexedTree", "avx_helper")
)]
mod tree_path_point_add;
#[codesnip::entry("TreePathUpdate", include("TreePathIndex", "SimdBinaryIndexedTree"))]
mod tree_path_update;
#[codesnip::entry("VertexSetDiameter", include("algebra", "zero_one"))]
mod vertex_set_diameter;
