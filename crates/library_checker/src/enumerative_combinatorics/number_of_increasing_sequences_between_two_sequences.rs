use competitive::algorithm::number_of_increasing_sequences_between_998244353;
use competitive::prelude::*;

#[verify::library_checker(
    "number_of_increasing_sequences_between_two_sequences",
    include("number_of_increasing_sequences_between")
)]
pub fn number_of_increasing_sequences_between_two_sequences(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, _m, a: [BoundedInt<usize, 131_071>; n], b: [BoundedInt<usize, 131_072>; n]);
    let ans = number_of_increasing_sequences_between_998244353(&a, &b);
    pp!(ans);
}
