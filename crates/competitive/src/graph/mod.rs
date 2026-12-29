//! graph structures and algorithms

#[cfg(target_arch = "x86_64")]
use crate::tools::{SimdBackend, simd_backend};
use crate::{
    algebra::{
        AbelianGroup, AddMulOperation, AdditiveOperation, Associative, DotProduct, Field, Group,
        Invertible, Magma, Monoid, Ring, SemiRing, Unital,
    },
    algorithm::{BitDpExt, RadixSortKey, SliceSortExt, dyadic_ranges},
    data_structure::{
        DialQueue, FibHashMap, PersistentMeldableHeap, PersistentMeldableHeapVersion, RadixHeapU64,
        RangeMinimumQuery, SegmentTree, UnionFind, UnionFindBase, WaveletMatrix, union_find,
    },
    math::Matrix,
    num::{Bounded, One, Zero},
    tools::{
        DecimalField, MarkedScan, PartialIgnoredOrd, Scan, ScanSource, advise_huge_pages,
        prefetch_block,
    },
    tree::{Cluster, LevelAncestor, RootedTree, StaticTopTreeDp},
};

#[codesnip::entry("AdjacencyListGraph")]
pub use self::adjacency_list::{AdjacencyListGraph, AdjacencyListGraphScanner};
#[codesnip::entry("minimum_assignment")]
pub use self::assignment::minimum_assignment;
#[codesnip::entry("biconnected_components")]
pub use self::biconnected_components::UndirectedComponents;
#[codesnip::entry("bipartite_edge_coloring")]
pub use self::bipartite_edge_coloring::bipartite_edge_coloring;
#[codesnip::entry("BipartiteMatching")]
pub use self::bipartite_matching::BipartiteMatching;
#[codesnip::entry("ClosureGraph")]
pub use self::closure::{ClosureGraph, UsizeGraph};
#[codesnip::entry("dulmage_mendelsohn_decomposition")]
pub use self::dulmage_mendelsohn_decomposition::dulmage_mendelsohn_decomposition;
#[codesnip::entry("DynamicStarMinimumCut")]
pub use self::dynamic_star_minimum_cut::DynamicStarMinimumCut;
#[codesnip::entry("EdgeListGraph")]
pub use self::edge_list::*;
#[codesnip::entry("EdgeListGraphScanner")]
pub use self::edge_list_scanner::*;
#[codesnip::entry("FunctionalGraph")]
pub use self::functional_graph::FunctionalGraph;
#[codesnip::entry("GeneralMatching")]
pub use self::general_matching::GeneralMatching;
#[codesnip::entry("GeneralWeightedMatching")]
pub use self::general_weighted_matching::GeneralWeightedMatching;
#[codesnip::entry("Graph")]
pub use self::graph_base::*;
#[codesnip::entry("GridGraph")]
pub use self::grid::{Adj4, Adj8, GridAdjacency, GridDirection, GridGraph};
#[codesnip::entry("IncrementalMinimumSpanningForest")]
pub use self::incremental_minimum_spanning_forest::IncrementalMinimumSpanningForest;
#[codesnip::entry("KruskalTree")]
pub use self::kruskal_tree::KruskalTree;
#[codesnip::entry("LineTree")]
pub use self::line_tree::LineTree;
#[codesnip::entry("LowLink")]
pub use self::low_link::LowLink;
#[codesnip::entry("Dinic")]
pub use self::maximum_flow::{Dinic, DinicBuilder, maximum_flow_with_lower_bounds};
#[codesnip::entry("PrimalDual")]
pub use self::minimum_cost_flow::{PrimalDual, PrimalDualBuilder};
#[codesnip::entry("minimum_spanning_tree_of_complete_graph")]
pub use self::minimum_spanning_tree_of_complete_graph::minimum_spanning_tree_of_complete_graph;
#[codesnip::entry("NetworkSimplex")]
pub use self::network_simplex::NetworkSimplex;
#[codesnip::entry("OfflineDynamicConnectivity")]
pub use self::offline_dynamic_connectivity::{DynamicComponents, OfflineDynamicConnectivity};
#[codesnip::entry("graph_order")]
pub use self::order::GraphOrderExt;
#[codesnip::entry("PathWeightedMatching")]
pub use self::path_weighted_matching::{PathWeightedMatching, path_weighted_matching_queries};
#[codesnip::entry("ProjectSelectionProblem")]
pub use self::project_selection_problem::ProjectSelectionProblem;
#[codesnip::entry("shortest_path")]
pub use self::shortest_path::{ShortestPathExt, ShortestPathSemiRing};
#[codesnip::entry("SparseGraph")]
pub use self::sparse_graph::*;
#[codesnip::entry("stable_matching")]
pub use self::stable_matching::stable_matching;
#[codesnip::entry("stable_roommates")]
pub use self::stable_roommates::stable_roommates;
#[codesnip::entry("steiner_tree")]
pub use self::steiner_tree::{SteinerTreeBuilder, SteinerTreeExt, SteinerTreeOutput};
#[codesnip::entry("StronglyConnectedComponent")]
pub use self::strongly_connected_component::StronglyConnectedComponent;
#[codesnip::entry("topological_sort")]
pub use self::topological_sort::TopologicalSortExt;
#[codesnip::entry("tree_decomposition_width_2")]
pub use self::tree_decomposition_width_2::TreeDecompositionWidth2;
#[codesnip::entry("TwoSatisfiability")]
pub use self::two_satisfiability::TwoSatisfiability;

#[codesnip::entry("AdjacencyListGraph", include("scanner", "Graph"))]
mod adjacency_list;
#[codesnip::entry("minimum_assignment")]
mod assignment;
#[codesnip::entry("biconnected_components", include("EdgeListGraph", "_low_link_dfs"))]
mod biconnected_components;
#[codesnip::entry("bipartite_coloring", include("SparseGraph"))]
mod bipartite_coloring;
#[codesnip::entry("bipartite_edge_coloring")]
mod bipartite_edge_coloring;
#[codesnip::entry("BipartiteMatching")]
mod bipartite_matching;
#[codesnip::entry("block_cut_tree", include("biconnected_components", "SparseGraph"))]
mod block_cut_tree;
#[codesnip::entry("cactus_cycles", include("EdgeListGraph", "_undirected_dfs"))]
mod cactus;
#[codesnip::entry(
    "chordal_graph_recognition",
    include("EdgeListGraph", "_packed_neighbors")
)]
mod chordal_graph_recognition;
#[codesnip::entry("chromatic_polynomial", include("EdgeListGraph"))]
mod chromatic_polynomial;
#[codesnip::entry("ClosureGraph", include("Graph"))]
mod closure;
#[codesnip::entry("complement_graph", include("EdgeListGraph", "_packed_neighbors"))]
mod complement_graph;
#[codesnip::entry(when("StronglyConnectedComponent", "SparseGraph"))]
mod condensation;
#[codesnip::entry("count_four_cycles", include("EdgeListGraph"))]
mod count_four_cycles;
#[codesnip::entry("count_spanning_tree", include("EdgeListGraph", "Matrix"))]
mod count_spanning_tree;
#[codesnip::entry("cycle_detection", include("EdgeListGraph"))]
mod cycle_detection;
#[codesnip::entry("cycle_detection_undirected", include("EdgeListGraph"))]
mod cycle_detection_undirected;
#[codesnip::entry(when("shortest_path", "DialQueue"))]
mod dijkstra_dial;
#[codesnip::entry(when("shortest_path", "RadixHeap"))]
mod dijkstra_radix;
#[codesnip::entry("dominator_tree", include("EdgeListGraph"))]
mod dominator_tree;
#[codesnip::entry(
    "dulmage_mendelsohn_decomposition",
    include("BipartiteMatching", "SparseGraph", "StronglyConnectedComponent")
)]
mod dulmage_mendelsohn_decomposition;
#[codesnip::entry(
    "DynamicStarMinimumCut",
    include("StaticTopTree", "extreme_set_tree", "bounded", "zero_one")
)]
mod dynamic_star_minimum_cut;
#[codesnip::entry("edge_coloring", include("EdgeListGraph", "FibonacciHash"))]
mod edge_coloring;
#[codesnip::entry("EdgeListGraph")]
mod edge_list;
#[codesnip::entry("EdgeListGraphScanner", when("EdgeListGraph", "scanner"))]
mod edge_list_scanner;
#[codesnip::entry("enumerate_cliques", include("EdgeListGraph"))]
mod enumerate_cliques;
#[codesnip::entry("enumerate_triangles", include("EdgeListGraph", "zero_one"))]
mod enumerate_triangles;
#[codesnip::entry("eulerian_trail", include("EdgeListGraph"))]
mod eulerian_trail;
#[codesnip::entry(
    "extreme_set_tree",
    include("EdgeListGraph", "FibonacciHash", "UnionFind")
)]
mod extreme_set_tree;
#[codesnip::entry(
    "FunctionalGraph",
    include("algebra", "TupleOperation", "LevelAncestor", "_huge_pages")
)]
mod functional_graph;
#[codesnip::entry("GeneralMatching")]
mod general_matching;
#[codesnip::entry("GeneralWeightedMatching", include("GeneralMatching"))]
mod general_weighted_matching;
#[codesnip::entry("Graph")]
mod graph_base;
#[codesnip::entry("graphvis", include("SparseGraph"))]
mod graphvis;
#[codesnip::entry("GridGraph", include("Graph"))]
mod grid;
#[codesnip::entry("IncrementalMinimumSpanningForest", include("avx_helper"))]
mod incremental_minimum_spanning_forest;
#[codesnip::entry(
    "k_shortest_walk",
    include("EdgeListGraph", "PersistentMeldableHeap", "RadixHeap")
)]
mod k_shortest_walk;
#[codesnip::entry(
    "KruskalTree",
    include("EdgeListGraph", "sort", "UnionFind", "avx_helper")
)]
mod kruskal_tree;
#[codesnip::entry("LineTree", include("KruskalTree", "RangeMinimumQuery"))]
mod line_tree;
#[codesnip::entry("LowLink", include("_low_link_dfs"))]
mod low_link;
#[codesnip::entry("_low_link_dfs", include("_undirected_dfs"))]
pub mod low_link_dfs;
#[codesnip::entry("Dinic", include("SparseGraph", "bounded", "zero_one"))]
mod maximum_flow;
#[codesnip::entry("maximum_independent_set", include("EdgeListGraph", "zero_one"))]
mod maximum_independent_set;
#[codesnip::entry("PrimalDual", include("SparseGraph"))]
mod minimum_cost_flow;
#[codesnip::entry("minimum_spanning_arborescence", include("EdgeListGraph", "algebra"))]
mod minimum_spanning_arborescence;
#[codesnip::entry(
    "minimum_spanning_tree",
    include("EdgeListGraph", "sort", "avx_helper")
)]
mod minimum_spanning_tree;
#[codesnip::entry("minimum_spanning_tree_of_complete_graph")]
mod minimum_spanning_tree_of_complete_graph;
#[codesnip::entry("NetworkSimplex", include("zero_one"))]
mod network_simplex;
#[codesnip::entry("OfflineDynamicConnectivity", include("UnionFind"))]
mod offline_dynamic_connectivity;
#[codesnip::entry("graph_order", include("Graph"))]
mod order;
#[codesnip::entry("_packed_neighbors", include("_huge_pages"))]
pub mod packed_neighbors;
#[codesnip::entry(
    "PathWeightedMatching",
    include("zero_one", "SegmentTree", "RangeMinimumQuery", "WaveletMatrix")
)]
mod path_weighted_matching;
#[codesnip::entry("is_planar", include("EdgeListGraph", "_undirected_dfs", "sort"))]
mod planarity;
#[codesnip::entry("ProjectSelectionProblem", include("Dinic"))]
mod project_selection_problem;
#[codesnip::entry("from_range_edges", include("SparseGraph", "dyadic_ranges"))]
mod range_edge;
#[codesnip::entry(
    "shortest_path",
    include("Graph", "ring", "PartialIgnoredOrd", "bounded")
)]
pub mod shortest_path;
#[codesnip::entry("SparseGraph", include("EdgeListGraphScanner", "Graph"))]
mod sparse_graph;
#[codesnip::entry("st_numbering", include("EdgeListGraph", "_undirected_dfs"))]
mod st_numbering;
#[codesnip::entry("stable_matching")]
mod stable_matching;
#[codesnip::entry("stable_roommates")]
mod stable_roommates;
#[codesnip::entry(
    "steiner_tree",
    include("shortest_path", "BitDp", "UnionFind", "avx_helper")
)]
mod steiner_tree;
#[codesnip::entry(
    "StronglyConnectedComponent",
    include("EdgeListGraph", "avx_helper", "_huge_pages")
)]
mod strongly_connected_component;
#[codesnip::entry(
    "topological_sort",
    include("EdgeListGraph", "Graph", "_packed_neighbors")
)]
mod topological_sort;
#[codesnip::entry(
    "tree_decomposition_width_2",
    include("EdgeListGraph", "_packed_neighbors", "avx_helper")
)]
mod tree_decomposition_width_2;
#[codesnip::entry("TwoSatisfiability", include("avx_helper"))]
mod two_satisfiability;
#[codesnip::entry("_undirected_dfs", include("_huge_pages", "_packed_neighbors"))]
pub mod undirected_dfs;
