use competitive::prelude::*;
use competitive::string::{SuffixArray, SuffixAutomaton};

#[verify::library_checker("number_of_substrings", include("SuffixArray"))]
pub fn number_of_substrings(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: Bytes);
    pp!(SuffixArray::number_of_substrings(&s));
}

#[verify::library_checker("number_of_substrings", include("SuffixAutomaton"))]
pub fn number_of_substrings_suffix_automaton(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: Bytes);
    let sa = SuffixAutomaton::from_iter(s.iter().map(|&c| c as usize));
    pp!(sa.number_of_substrings());
}
