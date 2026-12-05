use super::{BarrettReduction, Unsigned, prime_factors, primitive_root};

#[derive(Debug)]
pub struct ArbitraryModBinomial {
    modulus: u64,
    factors: Vec<(PrimePowerBinomial, u64)>,
}

impl ArbitraryModBinomial {
    pub fn new(modulus: u64, max_n: u64) -> Self {
        assert_ne!(modulus, 0);
        let factors = prime_factors(modulus)
            .into_iter()
            .map(|(p, e)| {
                let m = p.checked_pow(e).expect("prime power overflow");
                let other = modulus / m;
                let weight = other.mod_mul((other % m).mod_inv(m), modulus);
                (PrimePowerBinomial::new(p, e, m, max_n), weight)
            })
            .collect();
        Self { modulus, factors }
    }

    pub fn combination(&self, n: u64, k: u64) -> u64 {
        if k > n {
            return 0;
        }
        let k = k.min(n - k);
        let mut sum = 0u128;
        for (ppb, weight) in &self.factors {
            sum += ppb.combination(n, k) as u128 * *weight as u128;
        }
        (sum % self.modulus as u128) as u64
    }
}

const POW2_MAX_W: u32 = 13;
const POW2_MAX_E: u32 = 22;
const SMALL_PRIME_MAX_BASE: u64 = 127;
const SMALL_PRIME_ZERO: u8 = 0x80;
const ODD_PP_MAX_W: u64 = 17_000;
const ODD_PP_MAX_MOD: u64 = 1 << 20;
const ODD_PP_LOG_MASK: u64 = (1 << 20) - 1;
const ODD_PP_H_SHIFT: u32 = 20;
const ODD_PP_H_MASK: u64 = (1 << 10) - 1;
const ODD_PP_SW_SHIFT: u32 = 30;
const ODD_PP_SW_MASK: u64 = (1 << 20) - 1;
const ODD_PP_TOP_SHIFT: u32 = 50;

#[derive(Debug, Clone, Copy)]
struct FastDiv64 {
    d: u64,
    mult: u64,
    shift: u32,
}

impl FastDiv64 {
    // Exact for `n <= 1 << 63` and non-power-of-two `d >= 3`.
    fn new(d: u64) -> Self {
        let shift = d.ilog2();
        let mult = (1u128 << (64 + shift)).div_ceil(d as u128) as u64;
        Self { d, mult, shift }
    }

    #[inline(always)]
    fn div_rem(&self, n: u64) -> (u64, u64) {
        let q = (((n as u128 * self.mult as u128) >> 64) as u64) >> self.shift;
        (q, n - q * self.d)
    }

    #[inline(always)]
    fn div_rem_any(&self, n: u64) -> (u64, u64) {
        if n > 1 << 63 {
            (n / self.d, n % self.d)
        } else {
            self.div_rem(n)
        }
    }

    #[inline(always)]
    fn rem(&self, n: u64) -> u64 {
        self.div_rem(n).1
    }
}

#[derive(Debug)]
enum PrimePowerBinomial {
    Pow2(Pow2Binomial),
    SmallPrime(SmallPrimeBinomial),
    LargePrime(LargePrimeBinomial),
    OddPrimePower(OddPrimePowerBinomial),
    Generic(GenericBinomial),
}

impl PrimePowerBinomial {
    fn new(p: u64, e: u32, m: u64, max_n: u64) -> Self {
        if p == 2 && e <= POW2_MAX_E {
            let h = e.div_ceil(2).max(3).min(e);
            if e <= 2 || max_n >= (1u64 << h) - 1 {
                return Self::Pow2(Pow2Binomial::new(e, h));
            }
        }
        if e == 1 {
            if p <= SMALL_PRIME_MAX_BASE {
                let mut b = p;
                while b * p <= SMALL_PRIME_MAX_BASE {
                    b *= p;
                }
                if max_n >= b - 1 {
                    return Self::SmallPrime(SmallPrimeBinomial::new(p as u32, b as usize));
                }
            }
            if p < 1 << 31 && max_n >= p - 1 {
                return Self::LargePrime(LargePrimeBinomial::new(p as u32));
            }
        } else if p >= 3 && m < ODD_PP_MAX_MOD {
            let h = e.div_ceil(2);
            let b = p.pow(h);
            if max_n >= b - 1 {
                return Self::OddPrimePower(OddPrimePowerBinomial::new(
                    p as u32, e, m as u32, h, b as u32,
                ));
            }
        }
        Self::Generic(GenericBinomial::new(p, e, m, max_n))
    }

    fn combination(&self, n: u64, k: u64) -> u64 {
        match self {
            Self::Pow2(f) => f.combination(n, k),
            Self::SmallPrime(f) => f.combination(n, k),
            Self::LargePrime(f) => f.combination(n, k),
            Self::OddPrimePower(f) => f.combination(n, k),
            Self::Generic(f) => f.combination(n, k),
        }
    }
}

#[derive(Debug)]
struct Pow2Binomial {
    e: u32,
    h: u32,
    s: u32,
    w: u32,
    c: u32,
    tab: Vec<u32>,
    pow5: Vec<u32>,
}

impl Pow2Binomial {
    fn new(e: u32, h: u32) -> Self {
        let s = if e > 1 { POW2_MAX_W - h + 1 } else { 1 };
        let w = h + s - 1;
        let mask = (1u32 << e) - 1;
        let b = 1usize << h;
        let qbits = e - h;
        let qmask = (1u32 << qbits) - 1;
        let lshift = e.saturating_sub(2);
        let order_mask = (1u32 << lshift) - 1;
        let mut inv5_pows = [0u32; POW2_MAX_E as usize];
        let mut cur = 5u32.mod_inv(1 << e);
        for slot in &mut inv5_pows[..lshift as usize] {
            *slot = cur;
            cur = cur.wrapping_mul(cur);
        }
        let mut log_fac = vec![0u32; b];
        let mut h_tab = vec![0u32; b];
        let mut acc = 1u32;
        let mut hacc = 0u32;
        for r in 1..b {
            if r & 1 == 1 {
                acc = acc.wrapping_mul(r as u32) & mask;
                hacc = (hacc + (r as u32).mod_inv(qmask + 1)) & qmask;
            }
            let mut y = if acc & 2 == 0 {
                acc
            } else {
                acc.wrapping_neg() & mask
            };
            let mut log = 0u32;
            for (j, &inv5) in inv5_pows[..lshift as usize].iter().enumerate() {
                if (y >> (j + 2)) & 1 != 0 {
                    log |= 1 << j;
                    y = y.wrapping_mul(inv5) & mask;
                }
            }
            log_fac[r] = log;
            h_tab[r] = hacc;
        }
        let k0 = if qbits > 0 {
            let p5 = (2..h).fold(5u32, |x, _| x.wrapping_mul(x) & mask);
            ((p5 - 1) >> h).mod_inv(qmask + 1) << (h - 2)
        } else {
            0
        };
        let mut tab = vec![0u32; 1usize << w];
        for (x, slot) in tab.iter_mut().enumerate() {
            let (mut lg, mut hs, mut hc) = (0u32, 0u32, 0u32);
            for t in 0..s {
                let rt = (x >> t) & (b - 1);
                let ht = h_tab[rt];
                lg = lg.wrapping_add(log_fac[rt]);
                hc = hc.wrapping_add(((x >> (h + t)) as u32).wrapping_mul(ht));
                if s - 1 - t < qbits {
                    hs = hs.wrapping_add(ht << (s - 1 - t));
                }
            }
            lg = lg.wrapping_add(hc.wrapping_mul(k0));
            *slot = (lg & order_mask) | ((hs & qmask) << lshift);
        }
        let mut pow5 = vec![1u32; 1 << lshift];
        for i in 1..pow5.len() {
            pow5[i] = pow5[i - 1].wrapping_mul(5) & mask;
        }
        Self {
            e,
            h,
            s,
            w,
            c: acc.wrapping_sub(1) >> h,
            tab,
            pow5,
        }
    }

    fn combination(&self, n: u64, k: u64) -> u64 {
        let r = n - k;
        let carries = k ^ r ^ n;
        let v = carries.count_ones();
        if v >= self.e {
            return 0;
        }
        if self.e == 1 {
            return 1;
        }
        let sign_bits = (carries >> 2) ^ (n & (n >> 1)) ^ (k & (k >> 1)) ^ (r & (r >> 1));
        let neg = sign_bits.count_ones() & 1;
        let wmask = (self.tab.len() - 1) as u64;
        let (s, w, lshift) = (self.s, self.w, self.e - 2);
        let (mut nn, mut kk, mut rr, mut cw) = (n, k, r, carries >> w);
        let mut lsum = 0u32;
        let mut hsum = self.c.wrapping_mul((carries >> self.h).count_ones());
        while nn != rr {
            let vn = self.tab[(nn & wmask) as usize];
            let vk = self.tab[(kk & wmask) as usize];
            let vr = self.tab[(rr & wmask) as usize];
            lsum = lsum.wrapping_add(vn).wrapping_sub(vk).wrapping_sub(vr);
            let (hn, hk, hr) = (vn >> lshift, vk >> lshift, vr >> lshift);
            let (qn, qk) = ((nn >> w) as u32, (kk >> w) as u32);
            hsum = hsum
                .wrapping_add(qn.wrapping_mul(hn.wrapping_sub(hr)))
                .wrapping_sub(qk.wrapping_mul(hk.wrapping_sub(hr)))
                .wrapping_add(((cw as u32) & 1).wrapping_neg() & hr);
            (nn, kk, rr, cw) = (nn >> s, kk >> s, rr >> s, cw >> s);
        }
        let mut val = self.pow5[lsum as usize & (self.pow5.len() - 1)]
            .wrapping_mul(1u32.wrapping_add(hsum << self.h));
        if neg != 0 {
            val = val.wrapping_neg();
        }
        ((val << v) & ((1u32 << self.e) - 1)) as u64
    }
}

#[derive(Debug)]
struct SmallPrimeBinomial {
    b: usize,
    div_b3: FastDiv64,
    div_b: FastDiv64,
    div_pm1: BarrettReduction<u32>,
    log_tab: Vec<u8>,
    g_pow: Vec<u32>,
}

impl SmallPrimeBinomial {
    fn new(p: u32, b: usize) -> Self {
        let pu = p as usize;
        let g = primitive_root(p as u64) as u32;
        let mut g_pow = vec![1u32; pu - 1];
        let mut dlog = vec![SMALL_PRIME_ZERO; pu];
        dlog[1] = 0;
        for i in 1..pu - 1 {
            g_pow[i] = g_pow[i - 1] * g % p;
            dlog[g_pow[i] as usize] = i as u8;
        }
        let mut log_tab = vec![SMALL_PRIME_ZERO; b * b];
        let mut row = vec![0u32; b];
        row[0] = 1;
        for a in 0..b {
            for c in (1..=a).rev() {
                row[c] = (row[c] + row[c - 1]) % p;
            }
            for c in 0..=a {
                log_tab[a * b + c] = dlog[row[c] as usize];
            }
        }
        Self {
            b,
            div_b3: FastDiv64::new((b * b * b) as u64),
            div_b: FastDiv64::new(b as u64),
            div_pm1: BarrettReduction::new(p - 1),
            log_tab,
            g_pow,
        }
    }

    fn combination(&self, n: u64, k: u64) -> u64 {
        let bu = self.b;
        let mut lsum = 0u32;
        let (mut n, mut n3) = self.div_b3.div_rem_any(n);
        let (mut k, mut k3) = self.div_b3.div_rem_any(k);
        loop {
            let (nt, n0) = self.div_b.div_rem(n3);
            let (n2, n1) = self.div_b.div_rem(nt);
            let (kt, k0) = self.div_b.div_rem(k3);
            let (k2, k1) = self.div_b.div_rem(kt);
            let v0 = self.log_tab[n0 as usize * bu + k0 as usize];
            let v1 = self.log_tab[n1 as usize * bu + k1 as usize];
            let v2 = self.log_tab[n2 as usize * bu + k2 as usize];
            if (v0 | v1 | v2) >= SMALL_PRIME_ZERO {
                return 0;
            }
            lsum += v0 as u32 + v1 as u32 + v2 as u32;
            if k == 0 {
                return self.g_pow[self.div_pm1.rem(lsum) as usize] as u64;
            }
            (n, n3) = self.div_b3.div_rem(n);
            (k, k3) = self.div_b3.div_rem(k);
        }
    }
}

#[derive(Debug)]
struct LargePrimeBinomial {
    p: u32,
    div_p: FastDiv64,
    fact: Vec<u32>,
}

impl LargePrimeBinomial {
    fn new(p: u32) -> Self {
        let div_p = FastDiv64::new(p as u64);
        let mut fact = vec![1u32; p as usize];
        for i in 1..p as usize {
            fact[i] = div_p.rem(fact[i - 1] as u64 * i as u64) as u32;
        }
        Self { p, div_p, fact }
    }

    fn combination(&self, n: u64, k: u64) -> u64 {
        let pm1 = (self.p - 1) as usize;
        let (mut res, mut neg) = (1u64, 0usize);
        let (mut n, mut n0) = self.div_p.div_rem_any(n);
        let (mut k, mut k0) = self.div_p.div_rem_any(k);
        loop {
            if n0 < k0 {
                return 0;
            }
            let (ni, ki) = (n0 as usize, k0 as usize);
            neg ^= ni;
            let fn_fk = self.fact[ni] as u64 * self.fact[pm1 - ki] as u64;
            let t = self.div_p.rem(fn_fk);
            let d = self.div_p.rem(t * self.fact[pm1 - (ni - ki)] as u64);
            res = self.div_p.rem(res * d);
            if k == 0 {
                return if neg & 1 == 1 {
                    self.p as u64 - res
                } else {
                    res
                };
            }
            (n, n0) = self.div_p.div_rem(n);
            (k, k0) = self.div_p.div_rem(k);
        }
    }
}

#[derive(Debug)]
struct OddPrimePowerBinomial {
    lim_scaled: u32,
    h: u32,
    qmod: u32,
    phi: u32,
    log_w: u32,
    l_h: u32,
    div_s: FastDiv64,
    div_w: FastDiv64,
    div_wlo: FastDiv64,
    div_m: FastDiv64,
    div_pm1: BarrettReduction<u32>,
    div_phi: BarrettReduction<u32>,
    div_q: BarrettReduction<u32>,
    tab: Vec<u64>,
    ds: Vec<u16>,
    shift_q: Vec<u16>,
    g_pow: Vec<u32>,
    p_pow: Vec<u32>,
}

impl OddPrimePowerBinomial {
    fn new(p: u32, e: u32, m: u32, h: u32, b: u32) -> Self {
        let (mut s, mut w_size) = (1u32, b as u64);
        while w_size * p as u64 <= ODD_PP_MAX_W {
            w_size *= p as u64;
            s += 1;
        }
        let (w, s_u32, w_lo) = (h + s - 1, p.pow(s), b / p);
        let div_m = FastDiv64::new(m as u64);
        let mul_m = |a: u64, b: u64| div_m.rem(a * b);
        let (qmod, phi) = (m / b, m / p * (p - 1));
        let g1 = pow_mod(primitive_root(p as u64), (m / p) as u64, mul_m);
        let g = mul_m(g1, p as u64 + 1);
        let mut g_pow = vec![1u32; phi as usize];
        let mut dlog = vec![0u32; m as usize];
        for i in 1..phi as usize {
            g_pow[i] = mul_m(g_pow[i - 1] as u64, g) as u32;
            dlog[g_pow[i] as usize] = i as u32;
        }
        let mut log_fac = vec![0u32; b as usize];
        let mut h_tab = vec![0u32; b as usize];
        for r in 1..b as usize {
            (log_fac[r], h_tab[r]) = (log_fac[r - 1], h_tab[r - 1]);
            if !(r as u32).is_multiple_of(p) {
                let d = dlog[r];
                log_fac[r] = (log_fac[r] + d) % phi;
                h_tab[r] = (h_tab[r] + g_pow[((phi - d) % phi) as usize] % qmod) % qmod;
            }
        }
        let l_h = dlog[b as usize + 1];
        let max_exp = e.max(w) as usize;
        let mut p_pow = vec![1u32; max_exp + 1];
        for i in 1..=max_exp {
            p_pow[i] = p_pow[i - 1] * p;
        }
        let mut tab = vec![0u64; w_size as usize];
        for (x, slot) in tab.iter_mut().enumerate() {
            let xu = x as u32;
            let (mut lg, mut hs, mut hc) = (0u64, 0u64, 0u64);
            for t in 0..s as usize {
                let rt = ((xu / p_pow[t]) % b) as usize;
                let ht = h_tab[rt] as u64;
                lg += log_fac[rt] as u64;
                hc += (xu / p_pow[h as usize + t]) as u64 * ht;
                hs += (p_pow[s as usize - 1 - t] % qmod) as u64 * ht;
            }
            lg += (hc % qmod as u64) * l_h as u64;
            let h_val = hs % qmod as u64;
            let sw = ((xu % w_lo) * s_u32) as u64;
            let top = ((xu / w_lo) % qmod) as u64;
            *slot = (lg % phi as u64)
                | (h_val << ODD_PP_H_SHIFT)
                | (sw << ODD_PP_SW_SHIFT)
                | (top << ODD_PP_TOP_SHIFT);
        }
        let ds_len = s_u32.max(w_lo) as usize;
        let mut ds = vec![0u16; ds_len];
        for x in 1..ds_len {
            ds[x] = ds[x / p as usize] + (x % p as usize) as u16;
        }
        let shift_q = (0..qmod)
            .map(|q| ((q as u64 * s_u32 as u64) % qmod as u64) as u16)
            .collect();
        p_pow.truncate(e as usize);
        Self {
            lim_scaled: e * (p - 1),
            h,
            qmod,
            phi,
            log_w: log_fac[b as usize - 1],
            l_h,
            div_s: FastDiv64::new(s_u32 as u64),
            div_w: FastDiv64::new(w_size),
            div_wlo: FastDiv64::new(w_lo.max(3) as u64),
            div_m,
            div_pm1: BarrettReduction::new(p - 1),
            div_phi: BarrettReduction::new(phi),
            div_q: BarrettReduction::new(qmod),
            tab,
            ds,
            shift_q,
            g_pow,
            p_pow,
        }
    }

    fn combination(&self, orig_n: u64, orig_k: u64) -> u64 {
        let s_u32 = self.div_s.d as u32;
        let (mut n, mut nr) = self.div_s.div_rem_any(orig_n);
        let (mut k, mut kr) = self.div_s.div_rem_any(orig_k);
        let (mut cn, mut ck, mut cr) = ([0u16; 42], [0u16; 42], [0u16; 42]);
        let (mut cin, mut val_scaled, mut used) = (0u32, 0u32, 0usize);
        loop {
            let (nru, kru) = (nr as u32, kr as u32);
            let sub = kru + cin;
            let (rr, cout) = if nru >= sub {
                (nru - sub, 0u32)
            } else {
                (nru + s_u32 - sub, 1u32)
            };
            val_scaled += self.ds[kru as usize] as u32 + self.ds[rr as usize] as u32 + cin
                - self.ds[nru as usize] as u32
                - cout;
            if val_scaled >= self.lim_scaled {
                return 0;
            }
            (cn[used], ck[used], cr[used]) = (nru as u16, kru as u16, rr as u16);
            used += 1;
            cin = cout;
            if k == 0 && cin == 0 {
                break;
            }
            (n, nr) = self.div_s.div_rem(n);
            (k, kr) = self.div_s.div_rem(k);
        }
        let val = self.div_pm1.div(val_scaled);
        let low_c = if self.h > 1 {
            let n0 = self.div_wlo.div_rem_any(orig_n).1 as u32;
            let k0 = self.div_wlo.div_rem_any(orig_k).1 as u32;
            let (r0, ch1) = if n0 >= k0 {
                (n0 - k0, 0u32)
            } else {
                (n0 + self.div_wlo.d as u32 - k0, 1u32)
            };
            let d = self.ds[k0 as usize] as u32 + self.ds[r0 as usize] as u32
                - self.ds[n0 as usize] as u32
                - ch1;
            self.div_pm1.div(d)
        } else {
            0
        };
        let high_c = val - low_c;
        let (nq_tail, xn_init) = self.div_w.div_rem(n);
        let mut vn = self.tab[xn_init as usize];
        let mut vk = self.tab[0];
        let mut vr = vn;
        let mut lsum = (2 * used as u32) * self.phi + high_c * self.log_w;
        let qmod = self.qmod;
        let mut qn = (nq_tail % qmod as u64) as u32;
        let mut qk = 0u32;
        let mut hsum = 2 * (used as u32) * qmod * qmod;
        for j in (0..used).rev() {
            qn = self.shift_q[qn as usize] as u32 + (vn >> ODD_PP_TOP_SHIFT) as u32;
            if qn >= qmod {
                qn -= qmod;
            }
            qk = self.shift_q[qk as usize] as u32 + (vk >> ODD_PP_TOP_SHIFT) as u32;
            if qk >= qmod {
                qk -= qmod;
            }
            let xn = ((vn >> ODD_PP_SW_SHIFT) & ODD_PP_SW_MASK) as usize + cn[j] as usize;
            let xk = ((vk >> ODD_PP_SW_SHIFT) & ODD_PP_SW_MASK) as usize + ck[j] as usize;
            let xr = ((vr >> ODD_PP_SW_SHIFT) & ODD_PP_SW_MASK) as usize + cr[j] as usize;
            (vn, vk, vr) = (self.tab[xn], self.tab[xk], self.tab[xr]);
            lsum = lsum
                .wrapping_add((vn & ODD_PP_LOG_MASK) as u32)
                .wrapping_sub((vk & ODD_PP_LOG_MASK) as u32)
                .wrapping_sub((vr & ODD_PP_LOG_MASK) as u32);
            let hn = ((vn >> ODD_PP_H_SHIFT) & ODD_PP_H_MASK) as i32;
            let hk = ((vk >> ODD_PP_H_SHIFT) & ODD_PP_H_MASK) as i32;
            let hr = ((vr >> ODD_PP_H_SHIFT) & ODD_PP_H_MASK) as i32;
            // xk + xr + c_in = xn + c_w * W with c_in, c_w in {0, 1} and W >= 3 implies c_w = 1 iff xk + xr > xn.
            let cw = if xk + xr > xn { hr } else { 0 };
            let delta = (qn as i32) * (hn - hr) - (qk as i32) * (hk - hr) + cw;
            hsum = hsum.wrapping_add_signed(delta);
        }
        lsum += self.div_q.rem(hsum) * self.l_h;
        let res = self.g_pow[self.div_phi.rem(lsum) as usize] as u64;
        self.div_m.rem(res * self.p_pow[val as usize] as u64)
    }
}

#[derive(Debug)]
struct GenericBinomial {
    p: u64,
    e: u32,
    m: u64,
    delta: u64,
    bp: BarrettReduction<u64>,
    bm: BarrettReduction<u64>,
    bm128: BarrettReduction<u128>,
    fact: Vec<u64>,
    inv_fact: Vec<u64>,
}

impl GenericBinomial {
    fn new(p: u64, e: u32, m: u64, max_n: u64) -> Self {
        let bp = BarrettReduction::new(p);
        let bm = BarrettReduction::new(m);
        let bm128 = BarrettReduction::new(m as u128);
        let size = max_n.min(m - 1);
        assert!(size < usize::MAX as u64);
        let size = size as usize;
        let mut fact = vec![1u64; size + 1];
        let mut inv_fact = vec![1u64; size + 1];
        for i in 2..=size {
            fact[i] = if bp.rem(i as u64) == 0 {
                fact[i - 1]
            } else {
                bm128.rem(fact[i - 1] as u128 * i as u128) as u64
            };
        }
        inv_fact[size] = fact[size].mod_inv(m);
        for i in (3..=size).rev() {
            inv_fact[i - 1] = if bp.rem(i as u64) == 0 {
                inv_fact[i]
            } else {
                bm128.rem(inv_fact[i] as u128 * i as u128) as u64
            };
        }
        let delta = if p == 2 && e >= 3 { 1 } else { m - 1 };
        Self {
            p,
            e,
            m,
            delta,
            bp,
            bm,
            bm128,
            fact,
            inv_fact,
        }
    }

    #[cold]
    fn combination(&self, mut n: u64, mut k: u64) -> u64 {
        assert!((self.fact.len() - 1) as u64 >= n.min(self.m - 1));
        let (mut r, mut e0, mut eq, mut i, mut res) = (n - k, 0u64, 0u64, 0u32, 1u128);
        while n != r {
            res = self
                .bm128
                .rem(res * self.fact[self.bm.rem(n) as usize] as u128);
            res = self
                .bm128
                .rem(res * self.inv_fact[self.bm.rem(k) as usize] as u128);
            res = self
                .bm128
                .rem(res * self.inv_fact[self.bm.rem(r) as usize] as u128);
            (n, k, r) = (self.bp.div(n), self.bp.div(k), self.bp.div(r));
            let eps = n - k - r;
            e0 += eps;
            if e0 >= self.e as u64 {
                return 0;
            }
            i += 1;
            if i >= self.e {
                eq ^= eps & 1;
            }
        }
        if eq == 1 {
            res = self.bm128.rem(res * self.delta as u128);
        }
        let mul = |a: u64, b: u64| self.bm128.rem(a as u128 * b as u128) as u64;
        res = self.bm128.rem(res * pow_mod(self.p, e0, mul) as u128);
        res as u64
    }
}

fn pow_mod(mut x: u64, mut y: u64, mul: impl Fn(u64, u64) -> u64) -> u64 {
    let mut z = 1u64;
    while y > 0 {
        if y & 1 == 1 {
            z = mul(z, x);
        }
        x = mul(x, x);
        y >>= 1;
    }
    z
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        math::MemorizedFactorial,
        num::mint_basic::{MInt998244353, Modulo998244353},
        tools::Xorshift,
    };

    #[test]
    fn test_arbitrary_mod_binomial_small_mod() {
        let fallbacks = [
            (8, 6),
            (16, 6),
            (64, 6),
            (128, 14),
            (256, 14),
            (512, 30),
            (1024, 30),
            (25, 3),
            (243, 25),
            (131, 129),
        ];
        for (m, max_n) in (1..=200).map(|m| (m, 100)).chain(fallbacks) {
            let binom = ArbitraryModBinomial::new(m, max_n);
            let size = max_n as usize + 1;
            let mut dp = vec![vec![0u64; size]; size];
            dp[0][0] = 1 % m;
            for n in 1..size {
                dp[n][0] = 1 % m;
                for k in 1..=n {
                    dp[n][k] = dp[n - 1][k - 1].mod_add(dp[n - 1][k], m);
                }
            }
            for n in 0..=max_n {
                for k in 0..=max_n {
                    assert_eq!(binom.combination(n, k), dp[n as usize][k as usize]);
                }
            }
        }
    }

    #[test]
    fn test_arbitrary_mod_binomial_large_mod() {
        let mut rng = Xorshift::default();
        let edges = [
            (1 << 31) - 1,
            1 << 31,
            1 << 20,
            1 << 23,
            (1 << 32) - 1,
            1 << 32,
            1 << 63,
            u64::MAX - 58,
            u64::MAX,
        ];
        let randoms = (0..200).map(|_| rng.random(1..=1_000_000_000_000u64));
        for m in edges.into_iter().chain(randoms) {
            let binom = ArbitraryModBinomial::new(m, 100);
            let mut dp = vec![vec![0u64; 101]; 101];
            dp[0][0] = 1 % m;
            for n in 1..=100 {
                dp[n][0] = 1 % m;
                for k in 1..=n {
                    dp[n][k] = dp[n - 1][k - 1].mod_add(dp[n - 1][k], m);
                }
            }
            for n in 0..=100 {
                for k in 0..=100 {
                    assert_eq!(binom.combination(n, k), dp[n as usize][k as usize]);
                }
            }
        }
    }

    #[test]
    fn test_arbitrary_mod_binomial_prime_mod() {
        let mut rng = Xorshift::default();
        let binom = ArbitraryModBinomial::new(MInt998244353::get_mod() as _, 1_000_000);
        let fact = MemorizedFactorial::<Modulo998244353>::new(1_000_000);
        for _ in 0..100_000 {
            let n = rng.random(0..=1_000_000);
            let k = rng.random(0..=n);
            assert_eq!(
                binom.combination(n, k),
                fact.combination(n as _, k as _).inner() as u64
            );
        }
    }

    #[test]
    fn test_arbitrary_mod_binomial_large_n() {
        let mut rng = Xorshift::default();
        // Granville's theorem with the table of p-free factorials modulo p^e.
        let naive = |p: u64, e: u32| {
            let pe = p.pow(e);
            let mut fact = vec![1u64; pe as usize];
            for i in 1..pe as usize {
                fact[i] = if (i as u64).is_multiple_of(p) {
                    fact[i - 1]
                } else {
                    fact[i - 1].mod_mul(i as u64, pe)
                };
            }
            move |mut n: u64, mut k: u64| {
                let (mut r, mut num, mut den, mut vp, mut neg) = (n - k, 1u64, 1u64, 0, false);
                for step in 1.. {
                    if n == 0 {
                        break;
                    }
                    num = num.mod_mul(fact[(n % pe) as usize], pe);
                    den = den.mod_mul(fact[(k % pe) as usize], pe);
                    den = den.mod_mul(fact[(r % pe) as usize], pe);
                    (n, k, r) = (n / p, k / p, r / p);
                    let c = (n - k - r) as u32;
                    vp += c;
                    if vp >= e {
                        return 0;
                    }
                    neg ^= step >= e && c == 1;
                }
                let res = num.mod_mul(den.mod_inv(pe), pe).mod_mul(p.pow(vp), pe);
                if neg && !(p == 2 && e >= 3) {
                    (pe - res) % pe
                } else {
                    res
                }
            }
        };
        let edge_ns = [
            0u64,
            1,
            2,
            100,
            (1 << 63) - 1,
            1 << 63,
            (1 << 63) + 1,
            1_000_000_000_000_000_000,
            u64::MAX - 25,
            u64::MAX,
        ];
        let mods = [
            // 2^e: e <= 2, h = e, h < e, s > 1, and the largest e of the fast path
            2u64,
            4,
            8,
            32,
            128,
            1 << 13,
            1 << 19,
            1 << 22,
            // primes: single and multi-digit table bases, the largest table base, Wilson's theorem
            3,
            5,
            11,
            13,
            67,
            127,
            131,
            65537,
            999_983,
            // odd prime powers: h = 1, h > 1, s > 1, s = 1, m near and above 2^20
            9,
            27,
            243,
            531_441,
            823_543,
            371_293,
            24_389,
            17_161,
            1_030_301,
            1_042_441,
            1_062_961,
            // composites, including m > u32::MAX
            720_720,
            510_510,
            658_503,
            759_375,
            995_328,
            347_261,
            448_675,
            6_469_693_230,
            65_141_668_025,
        ];
        for m in mods {
            let binom = ArbitraryModBinomial::new(m, !0);
            let factors: Vec<_> = prime_factors(m)
                .into_iter()
                .map(|(p, e)| (p, e, p.pow(e), naive(p, e)))
                .collect();
            let mut pairs: Vec<(u64, u64)> = edge_ns
                .iter()
                .flat_map(|&n| (0..=25.min(n)).flat_map(move |d| [(n, d), (n, n - d)]))
                .collect();
            // n = k + r with a chosen number of carries in base p
            for i in 0..10_000 {
                let (p, e, _, _) = factors[i % factors.len()];
                let mut left = [0, e - 1, e, rng.random(0..=e + 1)][i / factors.len() % 4];
                let d = u64::MAX.ilog(p);
                pairs.push(loop {
                    let (mut k, mut r, mut pw, mut cin) = (0u128, 0u128, 1u128, 0);
                    for j in 0..d {
                        let carry = rng.random(0..d - j) < left;
                        left -= carry as u32;
                        let s = if carry {
                            rng.random(p - cin..=2 * p - 2)
                        } else {
                            rng.random(0..=p - 1 - cin)
                        };
                        let kd = rng.random(s.saturating_sub(p - 1)..=s.min(p - 1));
                        k += kd as u128 * pw;
                        r += (s - kd) as u128 * pw;
                        (pw, cin) = (pw * p as u128, carry as u64);
                    }
                    if let Ok(n) = u64::try_from(k + r) {
                        break (n, k as u64);
                    }
                });
            }
            let mut nonzero = 0;
            for (n, k) in pairs {
                let got = binom.combination(n, k);
                assert!(got < m);
                for (_, _, pe, naive) in &factors {
                    assert_eq!(got % pe, naive(n, k), "m={m} n={n} k={k}");
                }
                nonzero += (got != 0) as usize;
                if n < u64::MAX {
                    assert_eq!(binom.combination(n, n + 1), 0);
                }
            }
            assert!(nonzero >= 100, "m={m}");
        }
    }
}
