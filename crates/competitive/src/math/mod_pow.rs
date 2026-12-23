use super::BarrettReduction;

pub fn mod_pow(mut a: u64, mut k: u64, m: u64) -> u64 {
    if m == 1 {
        return 0;
    }
    let mut r = 1;
    if m <= u32::MAX as u64 {
        let br = BarrettReduction::<u64>::new(m);
        a %= m;
        while k > 0 {
            if k & 1 != 0 {
                r = br.rem(r * a);
            }
            a = br.rem(a * a);
            k >>= 1;
        }
    } else {
        while k > 0 {
            if k & 1 != 0 {
                r = (r as u128 * a as u128 % m as u128) as u64;
            }
            a = (a as u128 * a as u128 % m as u128) as u64;
            k >>= 1;
        }
    }
    r
}
