#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SimdBackend {
    Scalar,
    Avx2,
    Avx512,
}

#[inline]
pub fn avx512_supported() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    return is_x86_feature_detected!("avx512f")
        && is_x86_feature_detected!("avx512dq")
        && is_x86_feature_detected!("avx512cd")
        && is_x86_feature_detected!("avx512bw")
        && is_x86_feature_detected!("avx512vl");
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    false
}

#[inline]
pub fn simd_backend() -> SimdBackend {
    #[cfg(target_arch = "x86_64")]
    {
        if avx512_supported() {
            return SimdBackend::Avx512;
        }
        if is_x86_feature_detected!("avx2") {
            return SimdBackend::Avx2;
        }
    }
    SimdBackend::Scalar
}

/// Hints the cache for the contents of a sized block.
#[inline]
pub fn prefetch_block<T>(block: &T) {
    #[cfg(target_arch = "x86_64")]
    {
        let pointer = (block as *const T).cast::<u8>();
        // SAFETY: every offset is within the block.
        unsafe {
            for offset in (0..std::mem::size_of::<T>()).step_by(64) {
                std::arch::x86_64::_mm_prefetch(
                    pointer.add(offset).cast(),
                    std::arch::x86_64::_MM_HINT_T0,
                );
            }
        }
    }
    let _ = block;
}

#[macro_export]
macro_rules! avx_helper {
    (@dispatch $backend:path, $kind:ident; $avx512:expr, $avx2:expr, $scalar:expr) => {{
        #[cfg(target_arch = "x86_64")]
        {
            match $backend() {
                $kind::Avx512 => $avx512,
                $kind::Avx2 => $avx2,
                $kind::Scalar => $scalar,
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        $scalar
    }};
    (@dispatch_avx2_fma $avx2:expr, $scalar:expr) => {
        $crate::avx_helper!(@dispatch_avx2 + "fma"; $avx2, $scalar)
    };
    (@dispatch_avx2 $(+ $feature:tt)*; $avx2:expr, $scalar:expr) => {{
        #[cfg(target_arch = "x86_64")]
        {
            if is_x86_feature_detected!("avx2") $(&& is_x86_feature_detected!($feature))* {
                $avx2
            } else {
                $scalar
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        $scalar
    }};
    (@versions $avx512:ident, $avx2:ident; $($signature:tt)*) => {
        #[cfg(target_arch = "x86_64")]
        #[target_feature(enable = "avx512f,avx512dq,avx512cd,avx512bw,avx512vl")]
        fn $avx512 $($signature)*
        $crate::avx_helper!(@versions _, $avx2; $($signature)*);
    };
    (@versions _, $avx2:ident; $($signature:tt)*) => {
        #[cfg(target_arch = "x86_64")]
        #[target_feature(enable = "avx2")]
        fn $avx2 $($signature)*
    };
}
