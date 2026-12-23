use competitive::prelude::*;
use competitive::string::run_enumerate;

#[verify::library_checker("runenumerate", include("run_enumerate"), huge_pages)]
pub fn runenumerate(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(s: Bytes);
    let runs = run_enumerate(&s);
    pp!(runs.len());
    for (p, l, r) in runs {
        pp!(p, l, r);
    }
}
