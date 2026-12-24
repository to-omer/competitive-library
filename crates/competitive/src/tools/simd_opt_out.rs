/// Drops AVX-512 code and the SIMD code of the listed modules to shrink the binary.
/// Place this before the library modules.
#[cfg_attr(nightly, rust_minify::skip)]
macro_rules! is_x86_feature_detected {
    ("avx512f") => {
        false
    };
    ($feature:tt) => {
        !const {
            let module = module_path!().as_bytes();
            matches!(module.last_chunk(), Some(b"::sparse"))
                || matches!(module.last_chunk(), Some(b"::substitution_avx2"))
        } && ::std::is_x86_feature_detected!($feature)
    };
}
