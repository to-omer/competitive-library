use competitive::prelude::*;
use competitive::{
    algebra::AdditiveOperation, num::mint_basic::MInt998244353 as M, tree::RootedTreeScanner,
};

#[verify::library_checker(
    "tree_path_composite_sum",
    include("AdditiveOperation", "ReRooting", "TupleOperation", "MInt")
)]
pub fn tree_path_composite_sum(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, values: [M; n], (tree, edges): @RootedTreeScanner::<BoundedInt<usize, 199_999>, (M, M)>::new(n, 0));
    let dp = tree.reroot::<(AdditiveOperation<M>, AdditiveOperation<i32>)>(
        |&(sum, count), v| (sum + values[v], count + 1),
        |&(sum, count), _, _, e| {
            let (a, b) = edges[e];
            let sum = a.inner() as u64 * sum.inner() as u64 + b.inner() as u64 * count as u64;
            (M::from(sum), count)
        },
    );
    pp!(@it dp.iter().map(|value| value.0));
}
