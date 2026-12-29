use competitive::{
    graph::UndirectedEdgeListGraph,
    tools::Xorshift,
    tree::{MixedTree, RootedTree},
};
use criterion::{BatchSize, BenchmarkId, Criterion};
use std::hint::black_box;

pub fn bench_rooted_tree(c: &mut Criterion) {
    const SIZES: [usize; 3] = [1_000, 10_000, 100_000];
    let mut rng = Xorshift::default();
    let mut group = c.benchmark_group("rooted_tree");

    for n in SIZES {
        let edges = rng.random(MixedTree(n)).edges;
        group.bench_function(BenchmarkId::new("parent", n), |b| {
            b.iter(|| {
                let tree = RootedTree::from_edges(n, 0, edges.iter().copied());
                black_box(tree.parents()[n - 1]);
            })
        });
        group.bench_function(BenchmarkId::new("bottom_up_order", n), |b| {
            b.iter(|| {
                let tree = RootedTree::from_edges(n, 0, edges.iter().copied());
                black_box(tree.bottom_up().next_back());
            })
        });
        group.bench_function(BenchmarkId::new("dfs_preorder", n), |b| {
            b.iter(|| {
                let tree = RootedTree::from_edges(n, 0, edges.iter().copied()).dfs_preorder();
                black_box((tree.dfs_order().len(), tree.subtree_size(0)));
            })
        });
        group.bench_function(BenchmarkId::new("edge_indices", n), |b| {
            b.iter(|| {
                let tree = RootedTree::from_indexed_edges(n, 0, edges.iter().copied());
                black_box((tree.parents(), tree.parent_edges(), tree.edge_children()));
            })
        });
        group.bench_function(BenchmarkId::new("edge_list_parent", n), |b| {
            b.iter_batched(
                || edges.clone(),
                |edges| {
                    let graph = UndirectedEdgeListGraph::from_edges(n, edges);
                    let tree = graph.rooted_tree(0);
                    let parent = tree.parents();
                    black_box((tree.vertices_size(), parent[n - 1]));
                },
                BatchSize::LargeInput,
            )
        });
    }

    group.finish();
}
