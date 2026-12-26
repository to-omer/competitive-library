use competitive::prelude::*;
use competitive::{
    algorithm::{SbtNode, SbtPath, SternBrocotTree},
    num::URational,
};

#[codesnip::entry("Query")]
competitive::define_enum_scan! {
    enum Query: raw {
        "ENCODE_PATH" => EncodePath { a: u32, b: u32 }
        "DECODE_PATH" => DecodePath { k: BoundedInt<usize, 42> }
        "LCA" => Lca { a: u32, b: u32, c: u32, d: u32 }
        "ANCESTOR" => Ancestor { k: u32, a: u32, b: u32 }
        "RANGE" => Range { a: u32, b: u32 }
    }
}

#[verify::library_checker("stern_brocot_tree", include("Query", "stern_brocot_tree"))]
pub fn stern_brocot_tree(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(t);
    let mut path = Vec::new();
    for _ in 0..t {
        sc!(query: Query);
        match query {
            Query::EncodePath { a, b } => {
                path.clear();
                path.extend(SbtPath::runs(URational::new_unchecked(a, b)));
                let len = path.len() - usize::from(path.first() == Some(&0));
                pp!(len, !);
                for (i, &count) in path.iter().enumerate() {
                    if count == 0 {
                        continue;
                    }
                    if i % 2 == 0 {
                        pp!(@ns " R ", count, !);
                    } else {
                        pp!(@ns " L ", count, !);
                    }
                }
                pp!();
            }
            Query::DecodePath { k } => {
                let mut node = SbtNode::root();
                for _ in 0..k {
                    sc!(dir: char, count: u32);
                    if dir == 'L' {
                        node.down_left(count);
                    } else {
                        node.down_right(count);
                    }
                }
                let val = node.eval();
                pp!(val.num, val.den);
            }
            Query::Lca { a, b, c, d } => {
                let path1 = SbtPath::runs(URational::new_unchecked(a, b));
                let path2 = SbtPath::runs(URational::new_unchecked(c, d));
                let val = SbtNode::lca(path1, path2).eval();
                pp!(val.num, val.den);
            }
            Query::Ancestor { k, a, b } => {
                if let Some(node) = SbtNode::ancestor(URational::new_unchecked(a, b), k) {
                    let val = node.eval();
                    pp!(val.num, val.den);
                } else {
                    pp!("-1");
                }
            }
            Query::Range { a, b } => {
                let node = SbtNode::from(URational::new_unchecked(a, b));
                pp!(node.l.num, node.l.den, node.r.num, node.r.den);
            }
        }
    }
}
