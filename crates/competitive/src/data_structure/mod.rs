//! data structures

use crate::algebra::{
    AbelianGroup, AbelianMonoid, AdditiveOperation, ArrayOperation, BitXorOperation, Commutative,
    EmptyAct, EmptyActLazy, Group, Idempotent, IdempotentMonoid, Invertible, LazyMapAct,
    LazyMapMonoid, LazyMapMonoidWithKeyAct, Magma, MapAgg, MapMonoid, MaxOperation, MinOperation,
    Monoid, MonoidAct, ReversibleMapMonoid, SemiGroup, SemiRing, Unital, UpdateAct,
};
use crate::algorithm::{BitDpExt, RadixSortKey, SliceSortExt, previous_occurrences};
use crate::math::{Matrix, gcd};
#[cfg(target_arch = "x86_64")]
use crate::num::montgomery_simd;
use crate::num::{
    Bounded, DiscreteSteps, IntBase, One, RangeBoundsExt, Saturating, Signed, Unsigned, Zero,
};
use crate::num::{MIntBase, MIntConvert, mint_basic, montgomery};
use crate::tools::{
    Comparator, FastOutput, FastPrint, IteratorExt, SimdBackend, Xorshift, advise_huge_pages,
    comparator, prefetch_block, simd_backend,
};

#[codesnip::entry("Accumulate")]
pub use self::accumulate::{Accumulate, Accumulate2d, AccumulateKd};
#[codesnip::entry("Allocator")]
pub use self::allocator::{Allocator, BoxAllocator, MemoryPool};
#[codesnip::entry("BinaryIndexedTree")]
pub use self::binary_indexed_tree::BinaryIndexedTree;
#[codesnip::entry("BinaryIndexedTree2D")]
pub use self::binary_indexed_tree_2d::BinaryIndexedTree2D;
#[codesnip::entry("BinaryIndexedTree3D")]
pub use self::binary_indexed_tree_3d::BinaryIndexedTree3D;
#[codesnip::entry("BinaryTrie")]
pub use self::binary_trie::BinaryTrie;
#[codesnip::entry("BitVector")]
pub use self::bit_vector::{BitVector, BitVectorBlock, RankSelectDictionaries};
#[codesnip::entry("BitSet")]
pub use self::bitset::BitSet;
#[codesnip::entry("BlockSequence")]
pub use self::block_sequence::{BlockSequence, BlockSequenceBackend, BlockSequenceKernel};
#[codesnip::entry("BucketQueue")]
pub use self::bucket_queue::{BucketQueueI8, BucketQueueI16, BucketQueueU8, BucketQueueU16};
#[codesnip::entry("compress")]
pub use self::compress::{Compressor, HashCompress, OrderedCompressor, VecCompress};
#[codesnip::entry("CompressedBinaryIndexedTree")]
pub use self::compressed_binary_indexed_tree::{
    CompressedBinaryIndexedTree, CompressedBinaryIndexedTree1d, CompressedBinaryIndexedTree2d,
    CompressedBinaryIndexedTree3d, CompressedBinaryIndexedTree4d,
};
#[codesnip::entry("CompressedSegmentTree")]
pub use self::compressed_segment_tree::{
    CompressedSegmentTree, CompressedSegmentTree1d, CompressedSegmentTree2d,
    CompressedSegmentTree3d, CompressedSegmentTree4d,
};
#[codesnip::entry("container")]
pub use self::container::{Container, ContainerEntry};
#[codesnip::entry("Counter")]
pub use self::counter::{BTreeCounter, HashCounter};
#[codesnip::entry("DaryAddKernel")]
pub use self::dary_add_kernel::{DaryAddKernelI32, DaryAddKernelI64};
use self::dary_affine_kernel::dary_affine_arithmetic;
pub use self::dary_affine_kernel::{
    AffineFraction, DaryAffinePointKernel, DaryAffineSumKernel, DaryAssignCompositeKernel,
    DaryInvertibleCompositeKernel, InvertibleAffine, InvertibleAffineBlock, InvertibleAffineValue,
};
#[codesnip::entry("DaryBitSet")]
pub use self::dary_bitset::{BitSearch, DaryBitSet};
pub use self::dary_dual_segment_tree::{DaryDualKernel, DaryDualSegmentTree};
#[codesnip::entry("DaryHeap")]
pub use self::dary_heap::{
    DaryHeapI32, DaryHeapI64, DaryHeapI128, DaryHeapU32, DaryHeapU64, DaryHeapU128,
};
pub use self::dary_lazy_segment_tree::{DaryLazyKernel, DaryLazyPointKernel, DaryLazySegmentTree};
#[codesnip::entry("DaryNumericKernel")]
pub use self::dary_numeric_kernel::{
    DaryMaxKernelI32, DaryMaxKernelI64, DaryMinKernelI32, DaryMinKernelI64,
};
#[codesnip::entry("DaryPrefixGroup")]
pub use self::dary_prefix_group::DaryPrefixGroup;
#[codesnip::entry("DaryPrefixSumTree")]
pub use self::dary_prefix_sum_tree::{DaryPrefixSumTreeU32, DaryPrefixSumTreeU64};
pub use self::dary_segment_tree::{DarySegmentGroup, DarySegmentKernel, DarySegmentTree};
#[codesnip::entry("DenseRangeMap")]
pub use self::dense_range_map::DenseRangeMap;
#[codesnip::entry("DialQueue")]
pub use self::dial_queue::DialQueue;
#[codesnip::entry("DisjointSparseTable")]
pub use self::disjoint_sparse_table::DisjointSparseTable;
#[codesnip::entry("DoublyLinkedList")]
pub use self::doubly_linked_list::DoublyLinkedList;
#[codesnip::entry("DualSegmentTree")]
pub use self::dual_segment_tree::DualSegmentTree;
#[codesnip::entry("FibonacciHash")]
pub use self::fibonacci_hash::{
    FibHashMap, FibHashSet, FibonacciHasher, FibonacciHasheru32, FibonacciHasheru64,
};
#[codesnip::entry("HashMapU64")]
pub use self::hash_map_u64::{HashMapU64, HashMapU64Entry};
#[codesnip::entry("Imos2D")]
pub use self::imos_2d::Imos2D;
#[codesnip::entry("ImplicitAvlTree")]
pub use self::implicit_avl_tree::ImplicitAvlTree;
#[codesnip::entry("ImplicitSplayTree")]
pub use self::implicit_splay_tree::ImplicitSplayTree;
#[codesnip::entry("ImplicitTreap")]
pub use self::implicit_treap::ImplicitTreap;
#[codesnip::entry("Static2DTree")]
pub use self::kdtree::Static2DTree;
#[codesnip::entry("LazySegmentTree")]
pub use self::lazy_segment_tree::LazySegmentTree;
#[codesnip::entry("LazySegmentTreeMap")]
pub use self::lazy_segment_tree_map::LazySegmentTreeMap;
#[codesnip::entry("LiChaoTree")]
pub use self::li_chao_tree::{LiChaoLine, LiChaoTree, OfflineLiChaoTree, RangeLiChaoTree};
#[codesnip::entry("LineSet")]
pub use self::line_set::LineSet;
#[codesnip::entry("LineSet2D")]
pub use self::line_set_2d::LineSet2D;
#[codesnip::entry("MinMaxHeap")]
pub use self::min_max_heap::MinMaxHeap;
#[codesnip::entry("OfflineDoubleEndedPriorityQueue")]
pub use self::offline_double_ended_priority_queue::{
    OfflineDoubleEndedPriorityQueue, OfflineDoubleEndedPriorityQueueBuilder,
};
#[codesnip::entry("offline_range_kth_smallest")]
pub use self::offline_range_kth_smallest::offline_range_kth_smallest;
#[codesnip::entry("PairingHeap")]
pub use self::pairing_heap::PairingHeap;
#[codesnip::entry("PartiallyPersistentUnionFind")]
pub use self::partially_persistent_union_find::PartiallyPersistentUnionFind;
#[codesnip::entry("PartiallyRetroactivePriorityQueue")]
pub use self::partially_retroactive_priority_queue::PartiallyRetroactivePriorityQueue;
#[codesnip::entry("PersistentArray")]
pub use self::persistent_array::{PersistentArray, PersistentArrayVersion};
#[codesnip::entry("PersistentLazySegmentTree")]
pub use self::persistent_lazy_segment_tree::{
    PersistentLazySegmentTree, PersistentLazySegmentTreeVersion,
};
#[codesnip::entry("PersistentMeldableHeap")]
pub use self::persistent_meldable_heap::{PersistentMeldableHeap, PersistentMeldableHeapVersion};
#[codesnip::entry("PersistentQueue")]
pub use self::persistent_queue::{PersistentQueue, PersistentQueueVersion};
#[codesnip::entry("PersistentSegmentTree")]
pub use self::persistent_segment_tree::{PersistentSegmentTree, PersistentSegmentTreeVersion};
#[codesnip::entry("PersistentStack")]
pub use self::persistent_stack::{PersistentStack, PersistentStackVersion};
#[codesnip::entry("PersistentUnionFind")]
pub use self::persistent_union_find::{PersistentUnionFind, PersistentUnionFindVersion};
#[codesnip::entry("RadixHeap")]
pub use self::radix_heap::{RadixHeapU32, RadixHeapU64};
#[codesnip::entry("RangeAddBinaryIndexedTree")]
pub use self::range_add_binary_indexed_tree::RangeAddBinaryIndexedTree;
#[codesnip::entry("RangeAddBinaryIndexedTree2D")]
pub use self::range_add_binary_indexed_tree_2d::RangeAddBinaryIndexedTree2D;
#[codesnip::entry("RangeAddBinaryIndexedTree3D")]
pub use self::range_add_binary_indexed_tree_3d::RangeAddBinaryIndexedTree3D;
#[codesnip::entry("RangeAddRangeExtremum")]
pub use self::range_add_range_extremum::RangeAddRangeExtremum;
#[codesnip::entry("RangeArithmeticProgressionAdd")]
pub use self::range_ap_add::RangeArithmeticProgressionAdd;
#[codesnip::entry("RangeAssignRangeProduct")]
pub use self::range_assign_range_product::RangeAssignRangeProduct;
#[codesnip::entry("RangeFrequency")]
pub use self::range_frequency::RangeFrequency;
#[codesnip::entry("RangeLinearAddRangeMin")]
pub use self::range_linear_add_range_min::RangeLinearAddRangeMin;
#[codesnip::entry("RangeMap")]
pub use self::range_map::{RangeMap, RangeSet};
#[codesnip::entry("RangeMinimumQuery")]
pub use self::range_minimum_query::RangeMinimumQuery;
#[codesnip::entry("RangeMinimumSubsetSize")]
pub use self::range_minimum_subset_size::RangeMinimumSubsetSize;
#[codesnip::entry("RangeParallelUnionFind")]
pub use self::range_parallel_union_find::RangeParallelUnionFind;
#[codesnip::entry("RankSelectBitSet")]
pub use self::rank_select_bitset::RankSelectBitSet;
#[codesnip::entry("RectangleFold")]
pub use self::rectangle_fold::{PointAddRectangleFold, RectangleAddPointGet, dominance_fold_3d};
#[codesnip::entry("RemovableHeap")]
pub use self::removable_heap::{RemovableHeap, RemovableHeapBackend};
#[codesnip::entry("SegmentTree")]
pub use self::segment_tree::SegmentTree;
#[codesnip::entry("SegmentTree2D")]
pub use self::segment_tree_2d::SegmentTree2D;
#[codesnip::entry("SegmentTreeMap")]
pub use self::segment_tree_map::SegmentTreeMap;
pub use self::simd_binary_indexed_tree::{
    SimdBinaryIndexedTree, SimdFenwickGroup, SimdFenwickKernel,
};
#[codesnip::entry("SimdMonoid")]
pub use self::simd_monoid::SimdMonoid;
pub use self::simd_monoid_act::{SimdAggregateAct, SimdMonoidAct};
pub use self::simd_operations::SimdAddI64;
#[codesnip::entry("sliding_window_aggregation")]
pub use self::sliding_window_aggregation::{DequeAggregation, QueueAggregation};
#[codesnip::entry("slope_trick")]
pub use self::slope_trick::SlopeTrick;
#[codesnip::entry("SortableSegmentTree")]
pub use self::sortable_segment_tree::SortableSegmentTree;
#[codesnip::entry("SparseBinaryIndexedTree2D")]
pub use self::sparse_binary_indexed_tree_2d::SparseBinaryIndexedTree2D;
#[codesnip::entry("SparseSet")]
pub use self::sparse_set::SparseSet;
#[codesnip::entry("SparseTable2D")]
pub use self::sparse_table_2d::SparseTable2D;
#[codesnip::entry("SplayTree")]
pub use self::splay_tree::SplayTree;
#[codesnip::entry("SplitMultiset")]
pub use self::split_multiset::SplitMultiset;
#[codesnip::entry("SqrtTree")]
pub use self::sqrt_tree::{
    BucketOrder, SqrtFoldMap, SqrtFoldVec, SqrtIntoIter, SqrtIter, SqrtLazyMap, SqrtLazyVec,
    SqrtMap, SqrtMultiset, SqrtReversibleVec, SqrtSet, SqrtVec,
};
#[codesnip::entry("StaticRangeProduct")]
pub use self::static_range_product::StaticRangeProduct;
#[codesnip::entry("StaticSearch")]
pub use self::static_search::{SimdKey, StaticSearch};
#[codesnip::entry("SubmaskRangeQuery")]
pub use self::submask_range_query::SubmaskRangeQuery;
#[codesnip::entry("SuffixAggregation")]
pub use self::suffix_aggregation::SuffixAggregation;
#[codesnip::entry("transducer")]
pub use self::transducer::*;
#[codesnip::entry("TransitionTable")]
pub use self::transition_table::{SuffixCounts, TransitionTable};
#[codesnip::entry("Treap")]
pub use self::treap::{Treap, TreapData};
#[codesnip::entry("Trie")]
pub use self::trie::Trie;
#[codesnip::entry("UnionFind")]
pub use self::union_find::{
    MergingUnionFind, PotentializedUnionFind, UndoableUnionFind, UnionFind, UnionFindBase,
    UnionFindWithMembers,
};
#[codesnip::entry("VecMap")]
pub use self::vec_map::VecMap;
#[codesnip::entry("WaveletMatrix")]
pub use self::wavelet_matrix::{
    WaveletMatrix, WaveletMatrixFold, WaveletMatrixPointAdd, WaveletMatrixPointSet,
    WaveletMatrixWeighted,
};
#[codesnip::entry("WeightedSlopeTrick")]
pub use self::weighted_slope_trick::WeightedSlopeTrick;

#[codesnip::entry("Accumulate", include("algebra", "discrete_steps"))]
mod accumulate;
#[codesnip::entry("Allocator")]
mod allocator;
#[codesnip::entry("_avl_rope")]
pub mod avl_rope;
#[codesnip::entry("BinaryIndexedTree", include("algebra"))]
mod binary_indexed_tree;
#[codesnip::entry(
    "BinaryIndexedTree2D",
    include("algebra", "discrete_steps", "_huge_pages")
)]
mod binary_indexed_tree_2d;
#[codesnip::entry(
    "BinaryIndexedTree3D",
    include("algebra", "discrete_steps", "_huge_pages")
)]
mod binary_indexed_tree_3d;
#[codesnip::entry("binary_search_tree", include("Allocator", "LazyMapMonoid"))]
pub mod binary_search_tree;
#[codesnip::entry("BinaryTrie", include("algebra", "LazyMapMonoid"))]
mod binary_trie;
#[codesnip::entry("BitVector")]
mod bit_vector;
#[codesnip::entry("BitSet", include("discrete_steps"))]
mod bitset;
#[codesnip::entry(when("BitSet", "fastio"))]
mod bitset_fast_print;
#[codesnip::entry("BlockSequence", include("AdditiveOperation", "discrete_steps"))]
mod block_sequence;
#[codesnip::entry(
    when("BlockSequence", "DaryAffineSumKernel"),
    include("montgomery_simd", "DaryAffinePointKernel")
)]
mod block_sequence_affine;
#[codesnip::entry("BucketQueue")]
mod bucket_queue;
#[codesnip::entry("compress")]
mod compress;
#[codesnip::entry("CompressedBinaryIndexedTree", include("algebra"))]
mod compressed_binary_indexed_tree;
#[codesnip::entry("CompressedSegmentTree", include("algebra"))]
mod compressed_segment_tree;
#[codesnip::entry("container")]
mod container;
#[codesnip::entry("Counter")]
mod counter;
#[codesnip::entry("DaryAddKernel")]
mod dary_add_kernel;
mod dary_affine_kernel;
#[codesnip::entry("DaryBitSet", include("BitSet"))]
mod dary_bitset;
mod dary_dual_segment_tree;
#[codesnip::entry("DaryHeap", include("_simd"))]
mod dary_heap;
mod dary_lazy_segment_tree;
#[codesnip::entry(
    "DaryNumericKernel",
    when("DaryAddKernel", "DarySegmentTree"),
    include("_simd")
)]
mod dary_numeric_kernel;
#[codesnip::entry("DaryPrefixGroup", include("SimdMonoid", "DarySegmentTree"))]
mod dary_prefix_group;
#[codesnip::entry("DaryPrefixSumTree", include("_simd"))]
mod dary_prefix_sum_tree;
mod dary_segment_tree;
#[codesnip::entry("DenseRangeMap", include("DaryBitSet"))]
mod dense_range_map;
#[codesnip::entry("DialQueue")]
mod dial_queue;
#[codesnip::entry("DisjointSparseTable", include("algebra"))]
mod disjoint_sparse_table;
#[codesnip::entry("DoublyLinkedList")]
mod doubly_linked_list;
#[codesnip::entry("DualSegmentTree", include("MonoidAct", "discrete_steps"))]
mod dual_segment_tree;
#[codesnip::entry("FibonacciHash")]
mod fibonacci_hash;
#[codesnip::entry("HashMapU64")]
mod hash_map_u64;
#[codesnip::entry("Imos2D", include("algebra", "discrete_steps"))]
mod imos_2d;
#[codesnip::entry(
    "ImplicitAvlTree",
    include("_avl_rope", "LazyMapMonoid", "discrete_steps")
)]
mod implicit_avl_tree;
#[codesnip::entry(
    "ImplicitSplayTree",
    include("_implicit_tree", "_splay_operations", "discrete_steps")
)]
mod implicit_splay_tree;
#[codesnip::entry(
    "ImplicitTreap",
    include("_implicit_tree", "Xorshift", "discrete_steps")
)]
mod implicit_treap;
#[codesnip::entry("_implicit_tree", include("binary_search_tree"))]
mod implicit_tree;
#[codesnip::entry("Static2DTree")]
mod kdtree;
#[codesnip::entry(
    "LazySegmentTree",
    include("LazyMapMonoid", "discrete_steps", "avx_helper")
)]
mod lazy_segment_tree;
#[codesnip::entry("LazySegmentTreeMap", include("LazyMapMonoid", "discrete_steps"))]
mod lazy_segment_tree_map;
#[codesnip::entry("LiChaoTree", include("bounded", "integer", "sort", "zero_one"))]
mod li_chao_tree;
#[codesnip::entry("LineSet", include("bounded", "zero_one"))]
mod line_set;
#[codesnip::entry("LineSet2D", include("zero_one"))]
mod line_set_2d;
#[codesnip::entry("MinMaxHeap")]
mod min_max_heap;
#[codesnip::entry("OfflineDoubleEndedPriorityQueue", include("sort"))]
mod offline_double_ended_priority_queue;
#[codesnip::entry("offline_range_kth_smallest", include("sort", "_wavelet_matrix_batch"))]
mod offline_range_kth_smallest;
#[codesnip::entry("PairingHeap", include("Comparator", "MonoidAct"))]
mod pairing_heap;
#[codesnip::entry("PartiallyPersistentUnionFind")]
mod partially_persistent_union_find;
#[codesnip::entry("PartiallyRetroactivePriorityQueue")]
pub mod partially_retroactive_priority_queue;
#[codesnip::entry("PersistentArray")]
mod persistent_array;
#[codesnip::entry(
    "PersistentLazySegmentTree",
    include("StaticRangeProduct", "Accumulate", "LazyMapMonoid", "discrete_steps")
)]
mod persistent_lazy_segment_tree;
#[codesnip::entry("PersistentMeldableHeap")]
mod persistent_meldable_heap;
#[codesnip::entry("PersistentQueue")]
mod persistent_queue;
#[codesnip::entry(
    "PersistentSegmentTree",
    include("Allocator", "algebra", "discrete_steps")
)]
mod persistent_segment_tree;
#[codesnip::entry("PersistentStack")]
mod persistent_stack;
#[codesnip::entry("PersistentUnionFind", include("PersistentArray"))]
mod persistent_union_find;
#[codesnip::entry("RadixHeap")]
mod radix_heap;
#[codesnip::entry("RangeAddBinaryIndexedTree", include("zero_one"))]
mod range_add_binary_indexed_tree;
#[codesnip::entry(
    "RangeAddBinaryIndexedTree2D",
    include("BinaryIndexedTree2D", "ArrayOperation", "AdditiveOperation")
)]
mod range_add_binary_indexed_tree_2d;
#[codesnip::entry(
    "RangeAddBinaryIndexedTree3D",
    include("BinaryIndexedTree3D", "ArrayOperation", "AdditiveOperation")
)]
mod range_add_binary_indexed_tree_3d;
#[codesnip::entry("RangeAddRangeExtremum", include("discrete_steps", "avx_helper"))]
mod range_add_range_extremum;
#[codesnip::entry("RangeArithmeticProgressionAdd")]
mod range_ap_add;
#[codesnip::entry("RangeAssignRangeProduct", include("algebra", "discrete_steps"))]
mod range_assign_range_product;
#[codesnip::entry(
    "RangeFrequency",
    include(
        "BitVector",
        "FibonacciHash",
        "RankSelectBitSet",
        "discrete_steps",
        "previous_occurrences"
    )
)]
mod range_frequency;
#[codesnip::entry("RangeLinearAddRangeMin", include("discrete_steps"))]
mod range_linear_add_range_min;
#[codesnip::entry("RangeMap")]
mod range_map;
#[codesnip::entry("RangeMinimumQuery")]
mod range_minimum_query;
#[codesnip::entry(
    "RangeMinimumSubsetSize",
    include("BinaryIndexedTree", "AdditiveOperation", "TupleOperation")
)]
mod range_minimum_subset_size;
#[codesnip::entry("RangeParallelUnionFind", include("UnionFind", "gcd"))]
mod range_parallel_union_find;
#[codesnip::entry(
    "RankSelectBitSet",
    include("BitSet", "BitVector", "DaryPrefixSumTree")
)]
mod rank_select_bitset;
#[codesnip::entry(
    "RectangleFold",
    include("BinaryIndexedTree", "sort", "discrete_steps", "avx_helper")
)]
mod rectangle_fold;
#[codesnip::entry(when("RemovableHeap", "DaryHeap"))]
mod removable_dary_heap;
#[codesnip::entry("RemovableHeap")]
mod removable_heap;
#[codesnip::entry("SegmentTree", include("algebra", "discrete_steps", "_huge_pages"))]
mod segment_tree;
#[codesnip::entry("SegmentTree2D", include("algebra", "discrete_steps", "_huge_pages"))]
mod segment_tree_2d;
#[codesnip::entry("SegmentTreeMap", include("algebra", "discrete_steps"))]
mod segment_tree_map;
#[codesnip::entry("_simd", include("avx_helper"))]
pub mod simd;
mod simd_binary_indexed_tree;
#[codesnip::entry("SimdMonoid", include("algebra"))]
mod simd_monoid;
mod simd_monoid_act;
mod simd_operations;
#[codesnip::entry("sliding_window_aggregation", include("algebra"))]
mod sliding_window_aggregation;
#[codesnip::entry("slope_trick", include("zero_one"))]
mod slope_trick;
#[codesnip::entry("SortableSegmentTree", include("DaryBitSet", "SegmentTree", "integer"))]
mod sortable_segment_tree;
#[codesnip::entry("SparseBinaryIndexedTree2D", include("algebra", "discrete_steps"))]
mod sparse_binary_indexed_tree_2d;
#[codesnip::entry("SparseSet")]
mod sparse_set;
#[codesnip::entry("SparseTable2D", include("algebra", "discrete_steps", "_huge_pages"))]
mod sparse_table_2d;
#[codesnip::entry("_splay_operations", include("binary_search_tree"))]
pub mod splay_operations;
#[codesnip::entry("SplayTree", include("_splay_operations"))]
mod splay_tree;
#[codesnip::entry("SplitMultiset", include("RemovableHeap", "LazyMapMonoid"))]
mod split_multiset;
#[codesnip::entry("SqrtTree", include("LazyMapMonoid", "discrete_steps"))]
mod sqrt_tree;
#[codesnip::entry("StaticRangeProduct", include("DisjointSparseTable"))]
mod static_range_product;
#[codesnip::entry("StaticSearch", include("_simd"))]
mod static_search;
#[codesnip::entry("SubmaskRangeQuery", include("algebra", "BitDp", "Xorshift"))]
pub mod submask_range_query;
#[codesnip::entry("SuffixAggregation", include("algebra"))]
mod suffix_aggregation;
#[cfg_attr(
    nightly,
    codesnip::entry("transducer", include("AdditiveOperation", "container"))
)]
mod transducer;
pub mod transducer_examples;
#[codesnip::entry("TransitionTable", include("transducer", "integer", "Matrix"))]
mod transition_table;
#[codesnip::entry("Treap", include("binary_search_tree", "Xorshift"))]
pub mod treap;
#[codesnip::entry("Trie", include("algebra"))]
mod trie;
#[codesnip::entry("UnionFind", include("algebra", "TupleOperation"))]
pub mod union_find;
#[codesnip::entry("VecMap", include("container"))]
mod vec_map;
#[codesnip::entry(
    "WaveletMatrix",
    include(
        "BinaryIndexedTree",
        "BitVector",
        "compress",
        "SegmentTree",
        "AdditiveOperation",
        "TupleOperation",
        "_wavelet_matrix_batch"
    )
)]
mod wavelet_matrix;
#[codesnip::entry("_wavelet_matrix_batch")]
pub mod wavelet_matrix_batch;
#[codesnip::entry(
    "WeightedSlopeTrick",
    include("ImplicitAvlTree", "integer", "IteratorExt")
)]
mod weighted_slope_trick;
