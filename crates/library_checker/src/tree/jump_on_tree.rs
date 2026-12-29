use competitive::prelude::*;
use competitive::tree::{RootedTree, RootedTreeScanner};

#[verify::library_checker("jump_on_tree", include("TreeJump"), huge_pages)]
pub fn jump_on_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, edges: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 499_999>); iter n - 1]);
    let tree = RootedTree::from_edges_at_center(n, edges).tree_jump();
    sc!(queries: [(BoundedInt<u32, 499_999>, BoundedInt<u32, 499_999>, BoundedInt<u32, 499_999>); q]);
    let answers: Vec<_> = queries
        .into_iter()
        .map(|(s, t, i)| tree.jump(s as usize, t as usize, i as usize).unwrap_or(!0) as i32)
        .collect();
    pp!(@lf @it answers);
}

#[verify::library_checker("jump_on_tree", include("HeavyLightDecomposition"))]
pub fn jump_on_tree_hld(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, (tree, _): @RootedTreeScanner::<BoundedInt<usize, 499_999>>::new(n, 0));
    let hld = tree.hld();
    for _ in 0..q / 4 {
        sc!(queries: [(BoundedInt<u32, 499_999>, BoundedInt<u32, 499_999>, BoundedInt<u32, 499_999>); const 4]);
        pp!(@lf @it queries.map(|(s, t, i)| hld.jump(s as usize, t as usize, i as usize).unwrap_or(!0) as isize));
    }
    for (s, t, i) in sv!([(BoundedInt<u32, 499_999>, BoundedInt<u32, 499_999>, BoundedInt<u32, 499_999>); iter q % 4])
    {
        pp!(hld.jump(s as usize, t as usize, i as usize).unwrap_or(!0) as isize);
    }
}

#[verify::library_checker("jump_on_tree", include("EulerTour", "LevelAncestor"), huge_pages)]
pub fn jump_on_tree_level_ancestor(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, q, edges: [(BoundedInt<usize, 499_999>, BoundedInt<usize, 499_999>); iter n - 1]);
    let tree = RootedTree::from_edges(n, 0, edges);
    let la = tree.level_ancestor();
    let lca = tree.lca();
    for _ in 0..q {
        sc!(s: BoundedInt<usize, 499_999>, t: BoundedInt<usize, 499_999>, i: BoundedInt<usize, 499_999>);
        let l = lca.lca(s, t);
        let dl = la.depth(l);
        let ds = la.depth(s) - dl;
        let dt = la.depth(t) - dl;
        let ans = if i <= ds {
            la.la(s, i)
        } else if i <= ds + dt {
            la.la(t, ds + dt - i)
        } else {
            None
        };
        pp!(ans.unwrap_or(!0) as isize);
    }
}
