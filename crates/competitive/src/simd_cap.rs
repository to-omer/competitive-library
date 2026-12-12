// For capped standalone benchmarks, insert this file after any crate attributes
// and pass the same --cfg simd_max="avx2" or --cfg simd_max="scalar" as for Cargo.
#[cfg(any(simd_max = "avx2", simd_max = "scalar"))]
#[allow(unused_macros)]
macro_rules! is_x86_feature_detected {
    ($feature:tt) => {
        cfg!(simd_max = "avx2")
            && const {
                matches!(
                    $feature.as_bytes(),
                    b"avx2" | b"bmi1" | b"bmi2" | b"fma" | b"popcnt" | b"pclmulqdq"
                )
            }
            && ::std::is_x86_feature_detected!($feature)
    };
}
