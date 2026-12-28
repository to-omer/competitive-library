use competitive::graph::UndirectedEdgeListGraphScanner;
use competitive::prelude::*;

#[verify::library_checker("st_numbering", include("st_numbering"), huge_pages)]
pub fn st_numbering(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(cases);
    for _ in 0..cases {
        sc!(n, m, s, t, (graph, _): @UndirectedEdgeListGraphScanner::<BoundedInt<usize, 199_999>>::new(n, m));
        if let Some(ranks) = graph.st_numbering(s, t) {
            pp!("Yes"; @words ranks);
        } else {
            pp!("No");
        }
    }
}
