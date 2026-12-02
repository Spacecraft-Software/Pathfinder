// SPDX-FileCopyrightText: 1993 Sun Microsystems, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: SunPro AND LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `expm1` and `log1p` (`dbl-64/s_expm1.c`, `s_log1p.c`): fdlibm's, as
//! glibc keeps them, with their FMA builds.
//!
//! Developed at SunPro, a Sun Microsystems, Inc. business. Permission to
//! use, copy, modify, and distribute this software is freely granted,
//! provided that this notice is preserved.
//!
//! In the FMA build GCC fuses a product into the additions that are its
//! only uses ([`mla`]), when they are in the same basic block: a product
//! used past a branch, or whose value meets another path's at a join
//! (`lo` in `expm1`'s reduction), or that is also multiplied, stays apart.
//! Of two products added together, the one computed first is fused, the
//! other rounded (read off GCC's output for `s_log1p.c`).

use crate::bits::{hi, lo, mla, with_hi};

/// `__expm1`.
pub fn expm1<const FMA: bool>(mut x: f64) -> f64 {
    const HUGE: f64 = 1.0e+300;
    const TINY: f64 = 1.0e-300;
    const O_THRESHOLD: f64 = 7.09782712893383973096e+02;
    const LN2_HI: f64 = 6.93147180369123816490e-01;
    const LN2_LO: f64 = 1.90821492927058770002e-10;
    const INVLN2: f64 = 1.44269504088896338700e+00;
    const Q: [f64; 6] = [
        1.0,
        -3.33333333333331316428e-02,
        1.58730158725481460165e-03,
        -7.93650757867487942473e-05,
        4.00821782732936239552e-06,
        -2.01099218183624371326e-07,
    ];
    let mut hx = hi(x) as u32;
    let xsb = hx & 0x8000_0000;
    hx &= 0x7fff_ffff;
    if hx >= 0x4043_687a {
        if hx >= 0x4086_2e42 {
            if hx >= 0x7ff0_0000 {
                if (hx & 0xfffff) | lo(x) != 0 {
                    return x + x;
                }
                return if xsb == 0 { x } else { -1.0 };
            }
            if x > O_THRESHOLD {
                return HUGE * HUGE;
            }
        }
        if xsb != 0 {
            return TINY - 1.0;
        }
    }
    let k: i32;
    let mut c = 0.0;
    if hx > 0x3fd6_2e42 {
        let (h, l);
        if hx < 0x3ff0_a2b2 {
            if xsb == 0 {
                h = x - LN2_HI;
                l = LN2_LO;
                k = 1;
            } else {
                h = x + LN2_HI;
                l = -LN2_LO;
                k = -1;
            }
        } else {
            let half = if xsb == 0 { 0.5 } else { -0.5 };
            k = mla::<FMA>(INVLN2, x, half) as i32;
            let t = f64::from(k);
            h = mla::<FMA>(-t, LN2_HI, x);
            // `t * ln2_lo` meets the constants above at a join: apart.
            l = t * LN2_LO;
        }
        x = h - l;
        c = (h - x) - l;
    } else if hx < 0x3c90_0000 {
        let t = HUGE + x;
        return x - (t - (HUGE + x));
    } else {
        k = 0;
    }
    let hfx = 0.5 * x;
    let hxs = x * hfx;
    let r1 = mla::<FMA>(hxs, Q[1], 1.0);
    let h2 = hxs * hxs;
    let r2 = mla::<FMA>(hxs, Q[3], Q[2]);
    let h4 = h2 * h2;
    let r3 = mla::<FMA>(hxs, Q[5], Q[4]);
    let r1 = mla::<FMA>(h4, r3, mla::<FMA>(h2, r2, r1));
    let t = mla::<FMA>(-r1, hfx, 3.0);
    let mut e = hxs * ((r1 - t) / mla::<FMA>(-x, t, 6.0));
    if k == 0 {
        return x - mla::<FMA>(x, e, -hxs);
    }
    e = mla::<FMA>(x, e - c, -c);
    e -= hxs;
    if k == -1 {
        return mla::<FMA>(0.5, x - e, -0.5);
    }
    if k == 1 {
        if x < -0.25 {
            return -2.0 * (e - (x + 0.5));
        }
        return mla::<FMA>(2.0, x - e, 1.0);
    }
    if k <= -2 || k > 56 {
        let y = 1.0 - (e - x);
        let y = with_hi(y, hi(y).wrapping_add(k << 20));
        return y - 1.0;
    }
    let y;
    if k < 20 {
        let t = with_hi(1.0, 0x3ff0_0000 - (0x0020_0000 >> k));
        let v = t - (e - x);
        y = with_hi(v, hi(v).wrapping_add(k << 20));
    } else {
        let t = with_hi(1.0, (0x3ff - k) << 20);
        let mut v = x - (e + t);
        v += 1.0;
        y = with_hi(v, hi(v).wrapping_add(k << 20));
    }
    y
}

/// `__log1p`.
pub fn log1p<const FMA: bool>(x: f64) -> f64 {
    const LN2_HI: f64 = 6.93147180369123816490e-01;
    const LN2_LO: f64 = 1.90821492927058770002e-10;
    const TWO54: f64 = 1.80143985094819840000e+16;
    const LP: [f64; 8] = [
        0.0,
        6.666666666666735130e-01,
        3.999999999940941908e-01,
        2.857142874366239149e-01,
        2.222219843214978396e-01,
        1.818357216161805012e-01,
        1.531383769920937332e-01,
        1.479819860511658591e-01,
    ];
    let hx = hi(x);
    let ax = hx & 0x7fff_ffff;
    let mut k = 1;
    let mut f = 0.0;
    let mut hu = 0;
    let mut c = 0.0;
    if hx < 0x3fda_827a {
        if ax >= 0x3ff0_0000 {
            if x == -1.0 {
                return -TWO54 / 0.0;
            }
            return (x - x) / (x - x);
        }
        if ax < 0x3e20_0000 {
            if ax < 0x3c90_0000 {
                return x;
            }
            return mla::<FMA>(-(x * x), 0.5, x);
        }
        if hx > 0 || hx <= 0xbfd2_bec3_u32 as i32 {
            k = 0;
            f = x;
            hu = 1;
        }
    } else if hx >= 0x7ff0_0000 {
        return x + x;
    }
    if k != 0 {
        let mut u;
        if hx < 0x4340_0000 {
            u = 1.0 + x;
            hu = hi(u);
            k = (hu >> 20) - 1023;
            c = if k > 0 { 1.0 - (u - x) } else { x - (u - 1.0) };
            c /= u;
        } else {
            u = x;
            hu = hi(u);
            k = (hu >> 20) - 1023;
            c = 0.0;
        }
        hu &= 0x000f_ffff;
        if hu < 0x6a09e {
            u = with_hi(u, hu | 0x3ff0_0000);
        } else {
            k += 1;
            u = with_hi(u, hu | 0x3fe0_0000);
            hu = (0x0010_0000 - hu) >> 2;
        }
        f = u - 1.0;
    }
    let kd = f64::from(k);
    let hfsq = 0.5 * f * f;
    if hu == 0 {
        if f == 0.0 {
            if k == 0 {
                return 0.0;
            }
            c = mla::<FMA>(kd, LN2_LO, c);
            return mla::<FMA>(kd, LN2_HI, c);
        }
        // `R` is used in the branches below, not where it is computed: apart.
        let r = hfsq * mla::<FMA>(-0.666_666_666_666_666_66, f, 1.0);
        if k == 0 {
            return f - r;
        }
        let inner = (r - mla::<FMA>(kd, LN2_LO, c)) - f;
        return mla::<FMA>(kd, LN2_HI, -inner);
    }
    let s = f / (2.0 + f);
    let z = s * s;
    let z2 = z * z;
    let r2 = mla::<FMA>(z, LP[3], LP[2]);
    let z4 = z2 * z2;
    let r3 = mla::<FMA>(z, LP[5], LP[4]);
    let z6 = z4 * z2;
    let r4 = mla::<FMA>(z, LP[7], LP[6]);
    // `R1 + z2 * R2`: `R1 = z * Lp[1]` comes first, so it is the one fused.
    let r = if FMA {
        z.mul_add(LP[1], z2 * r2)
    } else {
        z * LP[1] + z2 * r2
    };
    let r = mla::<FMA>(z6, r4, mla::<FMA>(z4, r3, r));
    // `s * (hfsq + R)` is used in the branches below: apart.
    let t = s * (hfsq + r);
    if k == 0 {
        return f - (hfsq - t);
    }
    let inner = hfsq - (t + mla::<FMA>(kd, LN2_LO, c));
    mla::<FMA>(kd, LN2_HI, -(inner - f))
}

// Rust guideline compliant 2026-05-18
