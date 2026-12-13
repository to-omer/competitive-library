use competitive::{
    geometry::{ApproxOrd, Circle},
    num::Complex,
    prelude::*,
};

#[verify::aizu_online_judge("CGL_7_I", include("Circle"), judge = "judge_cgl_7_i")]
pub fn cgl_7_i(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(a: Complex<f64>, r: f64, b: Complex<f64>, s: f64);
    let x = Circle::new(a, r);
    let y = Circle::new(b, s);
    pp!(x.intersection_area(&y));
}

pub fn judge_cgl_7_i(_input: impl Read, output: impl Read, result: impl Read) -> bool {
    let Ok(expected) = read_all_unchecked(output).trim().parse::<f64>() else {
        return false;
    };
    let Ok(actual) = read_all_unchecked(result).trim().parse::<f64>() else {
        return false;
    };
    ((actual - expected) / expected.abs().max(1.0)).approx_eq(&0.)
}
