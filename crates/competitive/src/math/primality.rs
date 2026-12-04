use super::montgomery_reduction64::MontgomeryReduction64;

pub fn is_prime(n: u64) -> bool {
    if n.is_multiple_of(2) {
        return n == 2;
    }
    if n.is_multiple_of(3) {
        return n == 3;
    }
    if n.is_multiple_of(5) {
        return n == 5;
    }
    if n.is_multiple_of(7) {
        return n == 7;
    }
    if n < 121 {
        return n > 1;
    }
    let mont = MontgomeryReduction64::new(n);
    let radix = n.wrapping_neg();
    let one = if radix < n { radix } else { radix % n };
    let mut p = PARAMETER[(n % 840 / 2) as usize] as u64;
    if p == 0 {
        let symbols = nonresidue::<11>(n)
            | nonresidue::<13>(n)
            | nonresidue::<17>(n)
            | nonresidue::<19>(n)
            | nonresidue::<23>(n)
            | nonresidue::<29>(n)
            | nonresidue::<31>(n)
            | nonresidue::<37>(n)
            | nonresidue::<41>(n)
            | nonresidue::<43>(n);
        let q = symbols.trailing_zeros() as u64;
        if q == 64 {
            let bucket = ((n ^ (n >> 32)).wrapping_mul(0xdb4f0b9175ae2165) >> 59) as usize;
            let witness = WITNESSES[bucket] as u64;
            return if n < 1 << 62 {
                two_witnesses::<true>(&mont, n, one, witness)
            } else {
                two_witnesses::<false>(&mont, n, one, witness)
            };
        }
        if n.is_multiple_of(q) {
            return false;
        }
        // Every prime factor of q-4 is smaller than q, so (q*(q-4) / n) = -1.
        p = q - 2;
    }
    if n < 1 << 60 {
        test::<true>(&mont, n, one, p)
    } else {
        test::<false>(&mont, n, one, p)
    }
}

// The Jacobi symbols for P = 3, 4, 5, 6 depend on n mod lcm(5, 12, 21, 8) = 840.
// Store the first P giving -1, or zero when 2, 3, 5 and 7 all give +1 after trial division.
static PARAMETER: [u8; 420] = {
    let mut table = [0; 420];
    let mut i = 0;
    while i < table.len() {
        let n = 2 * i as u64 + 1;
        let mut p = 3;
        while p <= 6 {
            if jacobi(p * p - 4, n) == -1 {
                table[i] = p as u8;
                break;
            }
            p += 1;
        }
        i += 1;
    }
    table
};

// Keep base-2 strong pseudoprimes with (q / n) = +1 for every prime q <= 43.
// Bucket them by the high five bits of (n XOR (n >> 32)) * 0xdb4f0b9175ae2165 modulo 2^64.
// Each bucket uses the least base >= 3 that rejects every remaining member.
static WITNESSES: [u16; 32] = [
    251, 109, 509, 23, 201, 1299, 229, 43, 566, 109, 489, 773, 422, 79, 413, 535, 458, 109, 1527,
    373, 67, 249, 97, 166, 398, 358, 153, 443, 653, 269, 263, 173,
];

#[inline]
fn nonresidue<const Q: u64>(n: u64) -> u64 {
    const fn residues(q: u64) -> u64 {
        let mut bits = 0;
        let mut i = 1;
        while i <= q / 2 {
            bits |= 1 << (i * i % q);
            i += 1;
        }
        bits
    }
    let r = n % Q;
    let negative = Q % 4 == 3 && n % 4 == 3;
    let residue = (const { residues(Q) } >> r & 1 != 0) ^ negative;
    ((r == 0 || !residue) as u64) << Q
}

// Four-bit prefixes for P <= 15 and three-bit prefixes for odd P in 17..=41
// only need terms below max(15^16, 41^8) < 2^64.
static LUCAS_PREFIX: [[u64; 17]; 13] = lucas_prefix(3, 1);
static LUCAS_PREFIX_ODD: [[u64; 9]; 13] = lucas_prefix(17, 2);

// For each P, generate V_0=2, V_1=P and V_i=P*V_(i-1)-V_(i-2).
const fn lucas_prefix<const ROWS: usize, const TERMS: usize>(
    start: u64,
    step: u64,
) -> [[u64; TERMS]; ROWS] {
    let mut table = [[0; TERMS]; ROWS];
    let mut i = 0;
    while i < table.len() {
        let p = start + i as u64 * step;
        table[i][0] = 2;
        table[i][1] = p;
        let mut j = 2;
        while j < table[i].len() {
            table[i][j] = p * table[i][j - 1] - table[i][j - 2];
            j += 1;
        }
        i += 1;
    }
    table
}

const fn jacobi(mut a: u64, mut n: u64) -> i8 {
    let mut parity = 0;
    a %= n;
    while a != 0 {
        let twos = a.trailing_zeros();
        a >>= twos;
        parity ^= ((n >> 1) ^ (n >> 2)) & (twos & 1) as u64;
        parity ^= (a & n & 2) >> 1;
        (a, n) = (n % a, a);
    }
    if n != 1 {
        0
    } else if parity != 0 {
        -1
    } else {
        1
    }
}

fn test<const LAZY: bool>(mont: &MontgomeryReduction64, n: u64, one: u64, parameter: u64) -> bool {
    let double = |x| if x < n - x { x + x } else { x - (n - x) };
    let two = double(one);
    let encode = |x: u64| {
        let product = x as u128 * one as u128;
        (if product < n as u128 {
            product
        } else {
            product % n as u128
        }) as u64
    };
    let p = encode(parameter);
    let neg_two = n - two;
    let neg_p = n - p;
    let mul_sub = |a, b, c, neg_c| {
        if LAZY {
            mont.mul::<true>(a, b) + neg_c
        } else {
            mont.mul_sub(a, b, c)
        }
    };
    let square = |x| mul_sub(x, x, two, neg_two);
    let lucas_step = |a: &mut u64, b: &mut u64, bit: u64| {
        let mid = mul_sub(*a, *b, p, neg_p);
        let next = square(if bit == 0 { *a } else { *b });
        (*a, *b) = if bit == 0 { (next, mid) } else { (mid, next) };
    };

    // h and h+1 have the same bits above their trailing run of identical bits.
    // The Lucas ladder tracks V_k and V_(k+1), so both tests can use this prefix.
    let h = n >> 1;
    let s = h.trailing_zeros();
    let t = (h + 1).trailing_zeros();
    let (mut x, mut a, mut b) = (one, two, p);
    let mut high = 64 - h.leading_zeros();
    if !LAZY {
        let (width, values): (_, &[_]) = if parameter <= 15 {
            (4, &LUCAS_PREFIX[(parameter - 3) as usize])
        } else {
            (3, &LUCAS_PREFIX_ODD[(parameter as usize - 17) / 2])
        };
        if high >= (s | t) + width {
            high -= width;
            let prefix = (h >> high) as usize;
            (x, a, b) = (
                encode(1 << prefix),
                encode(values[prefix]),
                encode(values[prefix + 1]),
            );
        }
    }
    for i in (s | t..high).rev() {
        let bit = (h >> i) & 1;
        // Lazy multiplication returns less than 2n. Lucas adds n-c <= n, so its operands
        // stay below 3n. Products are below 9n² (Lucas) or 8n² (MR), hence below n * 2^64.
        if LAZY {
            x = mont.mul::<true>(x, x << bit);
        } else {
            x = mont.mul::<false>(x, x);
            if bit != 0 {
                x = double(x);
            }
        }
        lucas_step(&mut a, &mut b, bit);
    }
    if s > 0 {
        if !strong_miller_rabin::<LAZY>(mont, n, one, x, s) {
            return false;
        }
        for _ in 1..s {
            lucas_step(&mut a, &mut b, 0);
        }
        b = mul_sub(a, b, p, neg_p);
    }
    // Almost extra-strong Lucas test, Q=1 and Jacobi(P²-4, n)=-1.
    let first = canonical::<LAZY>(b, n);
    if first != two && first != neg_two {
        let mut zeros = t;
        while zeros > 0 && canonical::<LAZY>(b, n) != 0 {
            b = square(b);
            zeros -= 1;
        }
        if zeros == 0 {
            return false;
        }
    }
    if s != 0 {
        return true;
    }
    // The remaining t bits of h are ones. (2x)^(2^t) = 2*2^h, so a
    // single initial doubling replaces the factor of two at each step.
    // Here t >= 1 and the first lazy square is below 16n² < n * 2^64.
    x = if LAZY { x << 1 } else { double(x) };
    for _ in 0..t {
        x = mont.mul::<LAZY>(x, x);
    }
    let x = canonical::<LAZY>(x, n);
    x == two || x == neg_two
}

fn strong_miller_rabin<const LAZY: bool>(
    mont: &MontgomeryReduction64,
    n: u64,
    one: u64,
    mut x: u64,
    s: u32,
) -> bool {
    if canonical::<LAZY>(x, n) == one {
        return true;
    }
    let minus_one = n - one;
    for _ in 0..s {
        if canonical::<LAZY>(x, n) == minus_one {
            return true;
        }
        x = mont.mul::<LAZY>(x, x);
    }
    canonical::<LAZY>(x, n) == minus_one
}

fn two_witnesses<const LAZY: bool>(
    mont: &MontgomeryReduction64,
    n: u64,
    one: u64,
    witness: u64,
) -> bool {
    let h = n >> 1;
    let s = h.trailing_zeros();
    let mut d = (h >> s) >> 1;
    let two = if one < n - one {
        one + one
    } else {
        one - (n - one)
    };
    let a = (one as u128 * witness as u128 % n as u128) as u64;
    let (mut u, mut v) = (two, a);
    let (mut x, mut y) = (two, a);
    while d != 0 {
        u = mont.mul::<LAZY>(u, u);
        v = mont.mul::<LAZY>(v, v);
        if d & 1 != 0 {
            x = mont.mul::<LAZY>(x, u);
            y = mont.mul::<LAZY>(y, v);
        }
        d >>= 1;
    }
    strong_miller_rabin::<LAZY>(mont, n, one, x, s)
        && (a == 0 || strong_miller_rabin::<LAZY>(mont, n, one, y, s))
}

fn canonical<const LAZY: bool>(mut x: u64, n: u64) -> u64 {
    if LAZY && x >= n {
        x -= n;
        if x >= n {
            x -= n;
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Xorshift;
    use crate::tools::testutil::integer_boundary_values;

    #[test]
    fn test_primality() {
        let mut rng = Xorshift::default();
        let primes = crate::math::PrimeTable::new(1_000_000);
        for n in 1..=1_000_000 {
            assert_eq!(is_prime(n as u64), primes.is_prime(n));
        }
        let boundaries = integer_boundary_values!(u32);
        for n in boundaries
            .into_iter()
            .flat_map(|x| x.saturating_sub(16)..=x.saturating_add(16))
            .chain(rng.random_iter(..).take(10_000))
            .map(u64::from)
        {
            let expected = n >= 2 && (2..).take_while(|&d| d * d <= n).all(|d| n % d != 0);
            assert_eq!(is_prime(n), expected, "{n}");
        }
        for (a, b) in rng.random_iter((2..=u32::MAX, 2..=u32::MAX)).take(10_000) {
            let n = u64::from(a) * u64::from(b);
            assert!(!is_prime(n), "{a} * {b}");
        }
        for n in [
            (1 << 60) - 93,
            (1 << 60) + 33,
            (1 << 62) - 57,
            (1 << 62) + 135,
            u64::MAX - 58,
        ] {
            assert!(is_prime(n), "{n}");
        }
        assert!(!is_prime(18_446_744_066_047_760_377));
    }

    #[test]
    fn test_primality_residue_classes() {
        for n in [
            284_928_907_167_602_569,
            487_180_770_860_591_809,
            1_188_703_133_525_355_361,
            5_180_014_554_064_541_689,
            16_951_436_016_481_087_489,
            17_638_725_708_374_621_041,
            17_993_197_657_277_890_031,
        ] {
            assert!(is_prime(n), "{n}");
        }
        assert!(!is_prime(1093 * 1093));
    }
}
