use competitive::data_structure::Trie;
use competitive::prelude::*;

#[verify::library_checker("aho_corasick", include("Trie"), huge_pages)]
pub fn aho_corasick(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n: usize);
    let mut ac = Trie::with_capacity(26, 1_000_000);
    let mut terminals = Vec::with_capacity(n);
    for _ in 0..n {
        sc!(s: &str);
        terminals.push(
            s.bytes()
                .fold(0, |v, c| ac.insert_once_at(v, (c - b'a') as usize)),
        );
    }
    let (parents, links) = ac.into_links();
    pp!(links.len());
    for (v, &link) in links.iter().enumerate().skip(1) {
        pp!(parents[v], link);
    }
    pp!(@words terminals);
}
