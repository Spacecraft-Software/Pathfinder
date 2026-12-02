// SPDX-FileCopyrightText: 1993 Sun Microsystems, Inc.
// SPDX-FileCopyrightText: 1997-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: SunPro AND LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `lgamma_r` (fdlibm's `dbl-64/e_lgamma_r.c`, and glibc's own
//! `lgamma_neg.c` between -28 and -2) and `tgamma` (glibc's
//! `e_gamma_r.c`), with `math/mul_split.h`. One build each, so
//! `mul_split` is Dekker's; the `exp`, `log`, `sin` and the rest they call
//! are the dispatched ones. On x86-64 the products both take,
//! `__gamma_product` and `__lgamma_product`, are ldbl-96's, in `long
//! double` ([`F80`]).
//!
//! Developed at SunPro, a Sun Microsystems, Inc. business. Permission to
//! use, copy, modify, and distribute this software is freely granted,
//! provided that this notice is preserved.

use core::f64::consts::PI;

use crate::bits::{hi, lo};
use crate::exact::{frexp, scalbn};
use crate::f80::F80;
use crate::hex::hf;
use crate::tables::{
    LGAMMA_A0, LGAMMA_A1, LGAMMA_A2, LGAMMA_A3, LGAMMA_A4, LGAMMA_A5, LGAMMA_A6, LGAMMA_A7,
    LGAMMA_A8, LGAMMA_A9, LGAMMA_A10, LGAMMA_A11, LGAMMA_NEG_E_HI, LGAMMA_NEG_E_LO,
    LGAMMA_NEG_LGAMMA_COEFF, LGAMMA_NEG_LGAMMA_ZEROS, LGAMMA_NEG_POLY_COEFF, LGAMMA_PI, LGAMMA_R1,
    LGAMMA_R2, LGAMMA_R3, LGAMMA_R4, LGAMMA_R5, LGAMMA_R6, LGAMMA_S0, LGAMMA_S1, LGAMMA_S2,
    LGAMMA_S3, LGAMMA_S4, LGAMMA_S5, LGAMMA_S6, LGAMMA_T0, LGAMMA_T1, LGAMMA_T2, LGAMMA_T3,
    LGAMMA_T4, LGAMMA_T5, LGAMMA_T6, LGAMMA_T7, LGAMMA_T8, LGAMMA_T9, LGAMMA_T10, LGAMMA_T11,
    LGAMMA_T12, LGAMMA_T13, LGAMMA_T14, LGAMMA_TC, LGAMMA_TF, LGAMMA_TT, LGAMMA_TWO52, LGAMMA_U0,
    LGAMMA_U1, LGAMMA_U2, LGAMMA_U3, LGAMMA_U4, LGAMMA_U5, LGAMMA_V1, LGAMMA_V2, LGAMMA_V3,
    LGAMMA_V4, LGAMMA_V5, LGAMMA_W0, LGAMMA_W1, LGAMMA_W2, LGAMMA_W3, LGAMMA_W4, LGAMMA_W5,
    LGAMMA_W6,
};
use crate::{cos, exp, exp2, expm1, log, log1p, pow, sin};

/// `mul_split` without FMA: `x * y` as a product and its error (Dekker).
pub(crate) fn mul_split(x: f64, y: f64) -> (f64, f64) {
    const C: f64 = 134217729.0;
    let hi = x * y;
    let x1 = x * C;
    let y1 = y * C;
    let x1 = (x - x1) + x1;
    let y1 = (y - y1) + y1;
    let x2 = x - x1;
    let y2 = y - y1;
    (hi, (((x1 * y1 - hi) + x1 * y2) + x2 * y1) + x2 * y2)
}

/// `fast_two_sum`.
fn fast_two_sum(a: f64, b: f64) -> (f64, f64) {
    let hi = a + b;
    let e = hi - a;
    (hi, b - e)
}

/// `mul_expansion`.
fn mul_expansion(h1: f64, l1: f64, h2: f64, l2: f64) -> (f64, f64) {
    let (hi, lo) = mul_split(h1, h2);
    let r = h1 * l2 + h2 * l1;
    let (hi, e) = fast_two_sum(hi, r);
    (hi, lo - e)
}

/// `div_expansion`.
fn div_expansion(h1: f64, l1: f64, h2: f64, l2: f64) -> (f64, f64) {
    let hi = h1 / h2;
    let (a, b) = mul_split(hi, h2);
    let a = h1 - a;
    let a = a - b;
    let lo = a / h2;
    let r = (l1 * h2 - l2 * h1) / (h2 * h2);
    let (hi, e) = fast_two_sum(hi, r);
    let lo = lo + e;
    fast_two_sum(hi, lo)
}

/// `sin_pi` of `e_lgamma_r.c`: `-sin(pi * x)` for negative `x`.
fn sin_pi(x: f64) -> f64 {
    let ix = hi(x) & 0x7fff_ffff;
    if ix < 0x3fd0_0000 {
        return sin(LGAMMA_PI * x);
    }
    let mut y = -x;
    let mut z = y.floor();
    let n;
    if z != y {
        y *= 0.5;
        y = 2.0 * (y - y.floor());
        n = (y * 4.0) as i32;
    } else if ix >= 0x4340_0000 {
        y = 0.0;
        n = 0;
    } else {
        if ix < 0x4330_0000 {
            z = y + LGAMMA_TWO52;
        }
        let m = (lo(z) as i32) & 1;
        y = f64::from(m);
        n = m << 2;
    }
    let y = match n {
        0 => sin(LGAMMA_PI * y),
        1 | 2 => cos(LGAMMA_PI * (0.5 - y)),
        3 | 4 => sin(LGAMMA_PI * (1.0 - y)),
        5 | 6 => -cos(LGAMMA_PI * (y - 1.5)),
        _ => sin(LGAMMA_PI * (y - 2.0)),
    };
    -y
}

/// `__ieee754_lgamma_r`: `log|gamma(x)|` and the sign of `gamma(x)`.
pub fn lgamma_r(x: f64) -> (f64, i32) {
    let hx = hi(x);
    let lx = lo(x);
    let mut sign = 1;
    let ix = hx & 0x7fff_ffff;
    if ix >= 0x7ff0_0000 {
        return (x * x, sign);
    }
    if ix as u32 | lx == 0 {
        if hx < 0 {
            sign = -1;
        }
        return (1.0 / x.abs(), sign);
    }
    if ix < 0x3b90_0000 {
        if hx < 0 {
            return (-log(-x), -1);
        }
        return (-log(x), sign);
    }
    let mut x = x;
    let mut nadj = 0.0;
    if hx < 0 {
        if ix >= 0x4330_0000 {
            return (x.abs() / 0.0, sign);
        }
        if x < -2.0 && x > -28.0 {
            return lgamma_neg(x);
        }
        let t = sin_pi(x);
        if t == 0.0 {
            return (1.0 / t.abs(), sign);
        }
        nadj = log(LGAMMA_PI / (t * x).abs());
        if t < 0.0 {
            sign = -1;
        }
        x = -x;
    }
    let mut r;
    if ((ix - 0x3ff0_0000) as u32 | lx) == 0 || ((ix - 0x4000_0000) as u32 | lx) == 0 {
        r = 0.0;
    } else if ix < 0x4000_0000 {
        let (y, i);
        if ix <= 0x3fec_cccc {
            r = -log(x);
            if ix >= 0x3fe7_6944 {
                y = 1.0 - x;
                i = 0;
            } else if ix >= 0x3fcd_a661 {
                y = x - (LGAMMA_TC - 1.0);
                i = 1;
            } else {
                y = x;
                i = 2;
            }
        } else {
            r = 0.0;
            if ix >= 0x3ffb_b4c3 {
                y = 2.0 - x;
                i = 0;
            } else if ix >= 0x3ff3_b4c4 {
                y = x - LGAMMA_TC;
                i = 1;
            } else {
                y = x - 1.0;
                i = 2;
            }
        }
        match i {
            0 => {
                let z = y * y;
                let p1 = LGAMMA_A0
                    + z * (LGAMMA_A2
                        + z * (LGAMMA_A4 + z * (LGAMMA_A6 + z * (LGAMMA_A8 + z * LGAMMA_A10))));
                let p2 = z
                    * (LGAMMA_A1
                        + z * (LGAMMA_A3
                            + z * (LGAMMA_A5
                                + z * (LGAMMA_A7 + z * (LGAMMA_A9 + z * LGAMMA_A11)))));
                let p = y * p1 + p2;
                r += p - 0.5 * y;
            }
            1 => {
                let z = y * y;
                let w = z * y;
                let p1 = LGAMMA_T0
                    + w * (LGAMMA_T3 + w * (LGAMMA_T6 + w * (LGAMMA_T9 + w * LGAMMA_T12)));
                let p2 = LGAMMA_T1
                    + w * (LGAMMA_T4 + w * (LGAMMA_T7 + w * (LGAMMA_T10 + w * LGAMMA_T13)));
                let p3 = LGAMMA_T2
                    + w * (LGAMMA_T5 + w * (LGAMMA_T8 + w * (LGAMMA_T11 + w * LGAMMA_T14)));
                let p = z * p1 - (LGAMMA_TT - w * (p2 + y * p3));
                r += LGAMMA_TF + p;
            }
            _ => {
                let p1 = y
                    * (LGAMMA_U0
                        + y * (LGAMMA_U1
                            + y * (LGAMMA_U2 + y * (LGAMMA_U3 + y * (LGAMMA_U4 + y * LGAMMA_U5)))));
                let p2 = 1.0
                    + y * (LGAMMA_V1
                        + y * (LGAMMA_V2 + y * (LGAMMA_V3 + y * (LGAMMA_V4 + y * LGAMMA_V5))));
                r += -0.5 * y + p1 / p2;
            }
        }
    } else if ix < 0x4020_0000 {
        let i = x as i32;
        let y = x - f64::from(i);
        let p = y
            * (LGAMMA_S0
                + y * (LGAMMA_S1
                    + y * (LGAMMA_S2
                        + y * (LGAMMA_S3 + y * (LGAMMA_S4 + y * (LGAMMA_S5 + y * LGAMMA_S6))))));
        let q = 1.0
            + y * (LGAMMA_R1
                + y * (LGAMMA_R2
                    + y * (LGAMMA_R3 + y * (LGAMMA_R4 + y * (LGAMMA_R5 + y * LGAMMA_R6)))));
        r = 0.5 * y + p / q;
        let mut z = 1.0;
        // The `switch` falls through from `i` down to 3.
        if i >= 3 {
            for k in (3..=i).rev() {
                z *= y + f64::from(k - 1);
            }
            r += log(z);
        }
    } else if ix < 0x4390_0000 {
        let t = log(x);
        let z = 1.0 / x;
        let y = z * z;
        let w = LGAMMA_W0
            + z * (LGAMMA_W1
                + y * (LGAMMA_W2
                    + y * (LGAMMA_W3 + y * (LGAMMA_W4 + y * (LGAMMA_W5 + y * LGAMMA_W6)))));
        r = (x - 0.5) * (t - 1.0) + w;
    } else {
        r = x * (log(x) - 1.0);
    }
    if hx < 0 {
        r = nadj - r;
    }
    (r, sign)
}

/// `lg_sinpi`.
fn lg_sinpi(x: f64) -> f64 {
    if x <= 0.25 {
        sin(PI * x)
    } else {
        cos(PI * (0.5 - x))
    }
}

/// `lg_cospi`.
fn lg_cospi(x: f64) -> f64 {
    if x <= 0.25 {
        cos(PI * x)
    } else {
        sin(PI * (0.5 - x))
    }
}

/// `__lgamma_product`: `(1 + t / x) … (1 + t / (x + n - 1)) - 1`, in
/// `long double` as x86-64's (ldbl-96's `lgamma_product.c`).
fn lgamma_product(t: f64, x: f64, x_eps: f64, n: i32) -> f64 {
    let x_full = F80::from_f64(x).add(F80::from_f64(x_eps));
    let t = F80::from_f64(t);
    let one = F80::from_f64(1.0);
    let mut ret = F80::from_f64(0.0);
    for i in 0..n {
        let q = t.div(x_full.add(F80::from_i32(i)));
        ret = ret.add(q.mul(one.add(ret)));
    }
    ret.to_f64()
}

/// `__lgamma_neg`: `lgamma` for -28 < x < -2.
fn lgamma_neg(x: f64) -> (f64, i32) {
    const POLY_DEG: [usize; 8] = [10, 11, 12, 13, 13, 12, 11, 11];
    const POLY_END: [usize; 8] = [10, 22, 35, 49, 63, 76, 88, 100];
    let mut i = (-2.0 * x).floor() as i32;
    if i & 1 == 0 && f64::from(i) == -2.0 * x {
        return (1.0 / 0.0, 1);
    }
    let xn = f64::from(if i & 1 == 0 { -i / 2 } else { (-i - 1) / 2 });
    i -= 4;
    let sign = if i & 2 == 0 { -1 } else { 1 };
    let iu = i as usize;
    let x0_hi = LGAMMA_NEG_LGAMMA_ZEROS[2 * iu];
    let x0_lo = LGAMMA_NEG_LGAMMA_ZEROS[2 * iu + 1];
    let xdiff = x - x0_hi - x0_lo;
    if i < 2 {
        let j = ((-8.0 * x).floor() as i32 - 16) as usize;
        let xm = f64::from(-33 - 2 * j as i32) * 0.0625;
        let x_adj = x - xm;
        let deg = POLY_DEG[j];
        let end = POLY_END[j];
        let mut g = LGAMMA_NEG_POLY_COEFF[end];
        for k in 1..=deg {
            g = g * x_adj + LGAMMA_NEG_POLY_COEFF[end - k];
        }
        return (log1p(g * xdiff / (x - xn)), sign);
    }
    let x_idiff = (xn - x).abs();
    let x0_idiff = (xn - x0_hi - x0_lo).abs();
    let log_sinpi_ratio = if x0_idiff < x_idiff * 0.5 {
        log(lg_sinpi(x0_idiff) / lg_sinpi(x_idiff))
    } else {
        let x0diff2 = (if i & 1 == 0 { xdiff } else { -xdiff }) * 0.5;
        let sx0d2 = lg_sinpi(x0diff2);
        let cx0d2 = lg_cospi(x0diff2);
        let cot = lg_cospi(x_idiff) / lg_sinpi(x_idiff);
        log1p(2.0 * sx0d2 * (-sx0d2 + cx0d2 * cot))
    };
    let mut y0 = 1.0 - x0_hi;
    let mut y0_eps = -x0_hi + (1.0 - y0) - x0_lo;
    let mut y = 1.0 - x;
    let mut y_eps = -x + (1.0 - y);
    let mut log_gamma_adj = 0.0;
    if i < 6 {
        let n_up = (7 - i) / 2;
        let nu = f64::from(n_up);
        let ny0 = y0 + nu;
        let ny0_eps = y0 - (ny0 - nu) + y0_eps;
        y0 = ny0;
        y0_eps = ny0_eps;
        let ny = y + nu;
        let ny_eps = y - (ny - nu) + y_eps;
        y = ny;
        y_eps = ny_eps;
        let prodm1 = lgamma_product(xdiff, y - nu, y_eps, n_up);
        log_gamma_adj = -log1p(prodm1);
    }
    let log_gamma_high = xdiff
        * log1p((y0 - LGAMMA_NEG_E_HI - LGAMMA_NEG_E_LO + y0_eps) / LGAMMA_NEG_E_HI)
        + (y - 0.5 + y_eps) * log1p(xdiff / y)
        + log_gamma_adj;
    let y0r = 1.0 / y0;
    let yr = 1.0 / y;
    let y0r2 = y0r * y0r;
    let yr2 = yr * yr;
    let rdiff = -xdiff / (y * y0);
    let coeff = LGAMMA_NEG_LGAMMA_COEFF;
    let mut bterm = [0.0; 12];
    let mut dlast = rdiff;
    let mut elast = rdiff * yr * (yr + y0r);
    bterm[0] = dlast * coeff[0];
    for j in 1..12 {
        let dnext = dlast * y0r2 + elast;
        let enext = elast * yr2;
        bterm[j] = dnext * coeff[j];
        dlast = dnext;
        elast = enext;
    }
    let mut log_gamma_low = 0.0;
    for j in 0..12 {
        log_gamma_low += bterm[11 - j];
    }
    let log_gamma_ratio = log_gamma_high + log_gamma_low;
    (log_sinpi_ratio + log_gamma_ratio, sign)
}

/// `__gamma_product`: `x (x + 1) … (x + n - 1)` and its relative error,
/// in `long double` as x86-64's (ldbl-96's `gamma_product.c`).
fn gamma_product(x: f64, x_eps: f64, n: i32) -> (f64, f64) {
    let x_full = F80::from_f64(x).add(F80::from_f64(x_eps));
    let mut ret = x_full;
    for i in 1..n {
        ret = ret.mul(x_full.add(F80::from_i32(i)));
    }
    let fret = ret.to_f64();
    let f = F80::from_f64(fret);
    (fret, ret.sub(f).div(f).to_f64())
}

/// `gamma_positive`: `gamma(x)` for 0 < x < 184 as `r · 2^exp2_adj`.
fn gamma_positive(x: f64) -> (f64, i32) {
    const GAMMA_COEFF: [f64; 6] = [
        hf("0x1.5555555555555p-4"),
        hf("-0xb.60b60b60b60b8p-12"),
        hf("0x3.4034034034034p-12"),
        hf("-0x2.7027027027028p-12"),
        hf("0x3.72a3c5631fe46p-12"),
        hf("-0x7.daac36664f1f4p-12"),
    ];
    if x < 0.5 {
        return (exp(lgamma_r(x + 1.0).0) / x, 0);
    }
    if x <= 1.5 {
        return (exp(lgamma_r(x).0), 0);
    }
    if x < 6.5 {
        let n = (x - 1.5).ceil();
        let x_adj = x - n;
        let (prod, eps) = gamma_product(x_adj, 0.0, n as i32);
        return (exp(lgamma_r(x_adj).0) * prod * (1.0 + eps), 0);
    }
    let mut eps = 0.0;
    let mut x_eps = 0.0;
    let mut x_adj = x;
    let mut prod = 1.0;
    if x < 12.0 {
        let n = (12.0 - x).ceil();
        x_adj = x + n;
        x_eps = x - (x_adj - n);
        (prod, eps) = gamma_product(x_adj - n, x_eps, n as i32);
    }
    let x_adj_int = x_adj.round();
    let x_adj_frac = x_adj - x_adj_int;
    let (mut x_adj_mant, mut x_adj_log2) = frexp(x_adj);
    if x_adj_mant < core::f64::consts::FRAC_1_SQRT_2 {
        x_adj_log2 -= 1;
        x_adj_mant *= 2.0;
    }
    let exp2_adj = x_adj_log2.wrapping_mul(x_adj_int as i32);
    let (h1, l1) = mul_split(
        pow(x_adj_mant, x_adj),
        exp2(f64::from(x_adj_log2) * x_adj_frac),
    );
    let (h2, l2) = mul_split(exp(-x_adj), (2.0 * PI / x_adj).sqrt());
    let (h1, l1) = mul_expansion(h1, l1, h2, l2);
    let (h1, mut l1) = div_expansion(h1, l1, prod, prod * eps);
    let mut exp_adj = x_eps * log(x_adj);
    let mut bsum = GAMMA_COEFF[5];
    let x_adj2 = x_adj * x_adj;
    for i in 1..=5 {
        bsum = bsum / x_adj2 + GAMMA_COEFF[5 - i];
    }
    exp_adj += bsum / x_adj;
    l1 += h1 * expm1(exp_adj);
    (h1 + l1, exp2_adj)
}

/// `__ieee754_gamma_r`, then `__tgamma`'s sign.
pub fn tgamma(x: f64) -> f64 {
    let hx = hi(x);
    let lx = lo(x);
    let mut sign = 0;
    let ret;
    if (hx & 0x7fff_ffff) as u32 | lx == 0 {
        return 1.0 / x;
    }
    if hx < 0 && (hx as u32) < 0xfff0_0000 && x.round_ties_even() == x {
        return (x - x) / (x - x);
    }
    if hx as u32 == 0xfff0_0000 && lx == 0 {
        return x - x;
    }
    if hx & 0x7ff0_0000 == 0x7ff0_0000 {
        return x + x;
    }
    if x >= 172.0 {
        return f64::MAX * f64::MAX;
    }
    if x > 0.0 {
        let (tret, exp2_adj) = gamma_positive(x);
        ret = scalbn(tret, exp2_adj);
    } else if x >= -f64::EPSILON / 4.0 {
        ret = 1.0 / x;
    } else {
        let tx = x.trunc();
        sign = if tx == 2.0 * (tx / 2.0).trunc() {
            -1
        } else {
            1
        };
        if x <= -184.0 {
            ret = f64::MIN_POSITIVE * f64::MIN_POSITIVE;
        } else {
            let mut frac = tx - x;
            if frac > 0.5 {
                frac = 1.0 - frac;
            }
            let sinpix = if frac <= 0.25 {
                sin(PI * frac)
            } else {
                cos(PI * (0.5 - frac))
            };
            let (h2, exp2_adj) = gamma_positive(-x);
            let (h1, l1) = mul_split(sinpix, h2);
            let (h2, mut l2) = mul_split(h1, x);
            l2 += l1 * x;
            let h1 = hf("0x3.243f6a8885a3p+0");
            let l1 = hf("0x8.d313198a2e038p-56");
            let (h1, _) = div_expansion(h1, l1, h2, l2);
            ret = scalbn(-h1, exp2_adj.wrapping_neg());
        }
    }
    let ret = if ret.is_infinite() && x != 0.0 {
        if sign < 0 {
            -(-f64::MAX.copysign(ret) * f64::MAX)
        } else {
            f64::MAX.copysign(ret) * f64::MAX
        }
    } else if ret == 0.0 {
        if sign < 0 {
            -(-f64::MIN_POSITIVE.copysign(ret) * f64::MIN_POSITIVE)
        } else {
            f64::MIN_POSITIVE.copysign(ret) * f64::MIN_POSITIVE
        }
    } else {
        ret
    };
    if sign < 0 { -ret } else { ret }
}

// Rust guideline compliant 2026-05-18
