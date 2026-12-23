use competitive::prelude::*;
use competitive::string::{SuffixAutomaton, number_of_substrings_from_bytes};

#[verify::library_checker("number_of_substrings", include("number_of_substrings"), huge_pages)]
pub fn number_of_substrings(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: &str);
    pp!(number_of_substrings_from_bytes(s.as_bytes()));
}

#[verify::library_checker("number_of_substrings", include("SuffixAutomaton"), huge_pages)]
pub fn number_of_substrings_suffix_automaton(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: &str);
    let sa = SuffixAutomaton::from_bytes(s.as_bytes());
    pp!(sa.number_of_substrings());
}
