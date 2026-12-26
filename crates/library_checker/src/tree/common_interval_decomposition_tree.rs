use competitive::prelude::*;
use competitive::tree::{CommonIntervalKind, common_interval_decomposition};

#[verify::library_checker(
    "common_interval_decomposition_tree",
    include("common_interval_decomposition"),
    huge_pages
)]
pub fn common_interval_decomposition_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, p: [BoundedInt<usize, 499_999>; n]);
    let tree = common_interval_decomposition(&p);
    pp!(tree.len());
    for node in tree {
        let kind = if node.kind == CommonIntervalKind::Prime {
            "prime"
        } else {
            "linear"
        };
        pp!(
            node.parent as i32,
            node.range.start as u32,
            node.range.end as u32 - 1,
            kind
        );
    }
}
