use super::{Invertible, Matrix, Ring, advise_huge_pages};

impl<R> Matrix<R>
where
    R: Ring<T: PartialEq, Additive: Invertible>,
{
    /// Sums the weights of perfect matchings of a symmetric square matrix over a commutative ring.
    pub fn hafnian(&self) -> R::T {
        let n = self.shape.0;
        assert_eq!(n, self.shape.1);
        if n == 0 {
            return R::one();
        }
        if !n.is_multiple_of(2) {
            return R::zero();
        }
        let mut result = R::zero();
        if let Some((p, 1, _, out)) = R::residue_view(&self[0], std::slice::from_mut(&mut result))
            && (n as u128 - 1) * u128::from(p / 2).pow(2) + u128::from(p) <= i64::MAX as u128
        {
            let mut edges = vec![vec![0; n.next_multiple_of(8)]; n];
            for (row, source) in edges.iter_mut().zip(&self.data) {
                let (_, _, values, _) = R::residue_view(source, &mut []).unwrap();
                for (x, &y) in row.iter_mut().zip(values) {
                    *x = if y > p / 2 { y.wrapping_sub(p) } else { y } as i32;
                }
            }
            let value = crate::avx_helper!(@dispatch_avx2;
                // SAFETY: AVX2 was detected.
                unsafe { centered_avx2(&edges, p) }, centered(&edges, p, |x, y| {
                    x.iter().zip(y).map(|(&a, &b)| i64::from(a) * i64::from(b)).sum()
                })
            );
            out[0] = if value < 0 {
                (value as u32).wrapping_add(p)
            } else {
                value as u32
            };
            return result;
        }
        matchings(&self.data, R::zero(), R::one(), R::dot_product)
    }
}

#[inline(always)]
fn matchings<T>(edges: &[Vec<T>], zero: T, one: T, dot: impl Fn(&[T], &[T]) -> T) -> T
where
    T: Clone,
{
    let stride = edges[0].len();
    let mut closed = vec![zero.clone(); 1 << (edges.len() / 2)];
    closed[0] = one;
    let size = closed.len() / 2 * stride;
    let mut paths = Vec::with_capacity(size);
    advise_huge_pages(&mut paths);
    paths.resize(size, zero.clone());
    for i in (0..edges.len()).step_by(2) {
        let base = 1usize << (i / 2);
        for mask in 0..base {
            let (head, tail) = paths.split_at_mut((mask + 1) * stride);
            let row = &mut head[mask * stride..];
            // The open path starts at i. Its other components already form
            // a matching. Closing it at i+1 counts each matching exactly once.
            row[i] = closed[mask].clone();
            closed[base + mask] = dot(row, &edges[i + 1]);
            let mut unused = (base - 1) ^ mask;
            while unused != 0 {
                let j = 2 * unused.trailing_zeros() as usize;
                let bit = unused & unused.wrapping_neg();
                unused -= bit;
                let next = (bit - 1) * stride + j;
                tail[next] = dot(row, &edges[j + 1]);
                tail[next + 1] = dot(row, &edges[j]);
            }
            // Only columns whose pair is in the mask may survive between anchors.
            row[i] = zero.clone();
        }
    }
    closed.pop().unwrap()
}

#[inline(always)]
fn centered(edges: &[Vec<i32>], p: u32, dot: impl Fn(&[i32], &[i32]) -> i64) -> i32 {
    let half = i64::from(p / 2);
    // At most n-1 products contribute. The bound leaves room to bias the
    // signed sum into u64 by a multiple of p plus half a modulus.
    let bias = i64::MAX / i64::from(p) * i64::from(p);
    matchings(edges, 0, 1, |x, y| {
        let sum = dot(x, y).wrapping_add(bias).wrapping_add(half);
        ((sum as u64 % u64::from(p)) as i64 - half) as i32
    })
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn centered_avx2(edges: &[Vec<i32>], p: u32) -> i32 {
    use std::arch::x86_64::*;
    centered(edges, p, |x, y| {
        let mut sum = _mm256_setzero_si256();
        for (a, b) in x.as_chunks::<8>().0.iter().zip(y.as_chunks::<8>().0) {
            // SAFETY: each array occupies exactly one vector.
            let (a, b) = unsafe {
                (
                    std::mem::transmute::<[i32; 8], __m256i>(*a),
                    std::mem::transmute::<[i32; 8], __m256i>(*b),
                )
            };
            sum = _mm256_add_epi64(sum, _mm256_mul_epi32(a, b));
            let odd = _mm256_mul_epi32(_mm256_srli_epi64::<32>(a), _mm256_srli_epi64::<32>(b));
            sum = _mm256_add_epi64(sum, odd);
        }
        // SAFETY: the four lanes occupy exactly one vector.
        unsafe { std::mem::transmute::<__m256i, [i64; 4]>(sum) }
            .into_iter()
            .sum()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AddMulOperation, num::mint_basic::DynMIntU32 as M, rand, tools::Xorshift,
    };

    #[test]
    fn perfect_matchings() {
        let mut rng = Xorshift::default();
        for n in 0..=14 {
            for mode in 0..5 {
                let mut matrix = vec![vec![0i64; n]; n];
                for i in 0..n {
                    let (previous, current) = matrix.split_at_mut(i);
                    for (row, entry) in previous.iter_mut().zip(&mut current[0]) {
                        rand!(rng, weight: -4i64..=4);
                        *entry = match mode {
                            0 => 0,
                            1 => 1,
                            2 => -1,
                            3 => i64::from(weight == 0),
                            _ => weight,
                        };
                        row[i] = *entry;
                    }
                }
                let mut dp = vec![0; 1 << n];
                dp[0] = 1;
                for mask in 1usize..1 << n {
                    let first = mask.trailing_zeros() as usize;
                    let rest = mask & (mask - 1);
                    let mut partners = rest;
                    while partners != 0 {
                        let j = partners.trailing_zeros() as usize;
                        dp[mask] += matrix[first][j] * dp[rest ^ (1 << j)];
                        partners &= partners - 1;
                    }
                }
                let matrix = Matrix::<AddMulOperation<_>>::from_vec(matrix);
                let expected = dp[(1 << n) - 1];
                assert_eq!(matrix.hafnian(), expected);
                let matrix = matrix.map::<AddMulOperation<M>, _>(|&x| M::from(x));
                assert_eq!(matrix.hafnian(), M::from(expected));
            }
        }
    }

    #[test]
    fn residue_boundaries() {
        for p in [
            1,
            2,
            3,
            998_244_353,
            (1 << 31) + 1,
            3_506_826_111,
            3_506_826_113,
            u32::MAX,
        ] {
            M::set_mod(p);
            let h = M::new(p / 2);
            for n in (2..=20).step_by(2) {
                for last in [h, -h] {
                    let a = Matrix::<AddMulOperation<M>>::new_with((n, n), |i, j| {
                        if i.max(j) == n - 1 { last } else { h }
                    });
                    let expected = (3..n).step_by(2).fold(last, |acc, k| acc * h * M::from(k));
                    assert_eq!(a.hafnian(), expected);
                }
            }
        }
        M::set_mod(1_000_000_007);
    }
}
