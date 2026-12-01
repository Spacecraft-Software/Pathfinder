// SPDX-FileCopyrightText: 2018-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `pow` (`dbl-64/e_pow.c`): Arm's code in glibc, with its own `log` and
//! `exp` inline, and its FMA build ([`mla`] marks what GCC fuses there).

use crate::bits::{mla, of_u64, top12, u64_of};
use crate::exp::{oflow, uflow};
use crate::hex::hf;
use crate::log::{divzero, invalid};
use crate::tables::{
    EXP_INVLN2N, EXP_NEGLN2HIN, EXP_NEGLN2LON, EXP_POLY, EXP_SHIFT, EXP_TAB, POW_LOG_LN2HI,
    POW_LOG_LN2LO, POW_LOG_POLY, POW_LOG_TAB,
};

const SIGN_BIAS: u32 = 0x800 << 7;

/// `log_inline`: `log(x)` as a value and a tail.
fn log_inline<const FMA: bool>(ix: u64) -> (f64, f64) {
    const OFF: u64 = 0x3fe6_9555_0000_0000;
    let a = POW_LOG_POLY;
    let tmp = ix.wrapping_sub(OFF);
    let i = ((tmp >> (52 - 7)) % 128) as usize;
    let k = (tmp as i64) >> 52;
    let iz = ix.wrapping_sub(tmp & (0xfff << 52));
    let z = of_u64(iz);
    let kd = k as f64;
    let invc = POW_LOG_TAB[4 * i];
    let logc = POW_LOG_TAB[4 * i + 2];
    let logctail = POW_LOG_TAB[4 * i + 3];
    let (r, rhi, rlo);
    if FMA {
        r = z.mul_add(invc, -1.0);
        (rhi, rlo) = (0.0, 0.0);
    } else {
        let zhi = of_u64(iz.wrapping_add(1 << 31) & (u64::MAX << 32));
        let zlo = z - zhi;
        rhi = zhi * invc - 1.0;
        rlo = zlo * invc;
        r = rhi + rlo;
    }
    let t1 = mla::<FMA>(kd, POW_LOG_LN2HI, logc);
    let t2 = t1 + r;
    let lo1 = mla::<FMA>(kd, POW_LOG_LN2LO, logctail);
    let lo2 = t1 - t2 + r;
    let ar = a[0] * r;
    let ar2 = r * ar;
    let ar3 = r * ar2;
    let (hi, lo3, lo4);
    if FMA {
        hi = t2 + ar2;
        lo3 = ar.mul_add(r, -ar2);
        lo4 = t2 - hi + ar2;
    } else {
        let arhi = a[0] * rhi;
        let arhi2 = rhi * arhi;
        hi = t2 + arhi2;
        lo3 = rlo * (ar + arhi);
        lo4 = t2 - hi + arhi2;
    }
    let q = mla::<FMA>(
        ar2,
        mla::<FMA>(ar2, mla::<FMA>(r, a[6], a[5]), mla::<FMA>(r, a[4], a[3])),
        mla::<FMA>(r, a[2], a[1]),
    );
    // `p = ar3 * q` has one use, the sum below: fused.
    let lo = mla::<FMA>(ar3, q, lo1 + lo2 + lo3 + lo4);
    let y = hi + lo;
    (y, hi - y + lo)
}

/// `specialcase` of `e_pow.c`, which keeps the sign.
fn special<const FMA: bool>(tmp: f64, mut sbits: u64, ki: u64) -> f64 {
    if ki & 0x8000_0000 == 0 {
        sbits = sbits.wrapping_sub(1009 << 52);
        let scale = of_u64(sbits);
        return hf("0x1p1009") * mla::<FMA>(scale, tmp, scale);
    }
    sbits = sbits.wrapping_add(1022 << 52);
    let scale = of_u64(sbits);
    // `scale * tmp` is shared with the block below, so it is not fused.
    let mut y = scale + scale * tmp;
    if y.abs() < 1.0 {
        let one = if y < 0.0 { -1.0 } else { 1.0 };
        let mut lo = scale - y + scale * tmp;
        let hi = one + y;
        lo = one - hi + y + lo;
        y = (hi + lo) - one;
        if y == 0.0 {
            y = of_u64(sbits & 0x8000_0000_0000_0000);
        }
    }
    hf("0x1p-1022") * y
}

/// `exp_inline`: `sign * exp(x + xtail)`.
fn exp_inline<const FMA: bool>(x: f64, xtail: f64, sign_bias: u32) -> f64 {
    let mut abstop = top12(x) & 0x7ff;
    if abstop.wrapping_sub(top12(hf("0x1p-54"))) >= top12(512.0) - top12(hf("0x1p-54")) {
        if abstop.wrapping_sub(top12(hf("0x1p-54"))) >= 0x8000_0000 {
            let one = 1.0 + x;
            return if sign_bias != 0 { -one } else { one };
        }
        if abstop >= top12(1024.0) {
            return if u64_of(x) >> 63 != 0 {
                uflow(sign_bias != 0)
            } else {
                oflow(sign_bias != 0)
            };
        }
        abstop = 0;
    }
    let mut kd = mla::<FMA>(EXP_INVLN2N, x, EXP_SHIFT);
    let ki = u64_of(kd);
    kd -= EXP_SHIFT;
    let mut r = mla::<FMA>(kd, EXP_NEGLN2LON, mla::<FMA>(kd, EXP_NEGLN2HIN, x));
    r += xtail;
    let idx = (2 * (ki % 128)) as usize;
    let top = ki.wrapping_add(u64::from(sign_bias)) << (52 - 7);
    let tail = of_u64(EXP_TAB[idx]);
    let sbits = EXP_TAB[idx + 1].wrapping_add(top);
    let r2 = r * r;
    let [c2, c3, c4, c5] = EXP_POLY;
    let tmp = mla::<FMA>(
        r2 * r2,
        mla::<FMA>(r, c5, c4),
        mla::<FMA>(r2, mla::<FMA>(r, c3, c2), tail + r),
    );
    if abstop == 0 {
        return special::<FMA>(tmp, sbits, ki);
    }
    let scale = of_u64(sbits);
    mla::<FMA>(scale, tmp, scale)
}

/// `checkint`: 0 if not an integer, 1 if odd, 2 if even.
fn checkint(iy: u64) -> i32 {
    let e = (iy >> 52 & 0x7ff) as i32;
    if e < 0x3ff {
        return 0;
    }
    if e > 0x3ff + 52 {
        return 2;
    }
    if iy & ((1 << (0x3ff + 52 - e)) - 1) != 0 {
        return 0;
    }
    if iy & (1 << (0x3ff + 52 - e)) != 0 {
        return 1;
    }
    2
}

/// `zeroinfnan`.
fn zeroinfnan(i: u64) -> bool {
    (i << 1).wrapping_sub(1) >= (u64_of(f64::INFINITY) << 1) - 1
}

/// `__pow`. A signaling NaN cannot reach it from jq, so
/// `issignaling_inline` is left out.
pub fn pow<const FMA: bool>(x: f64, y: f64) -> f64 {
    let mut sign_bias = 0;
    let mut ix = u64_of(x);
    let iy = u64_of(y);
    let mut topx = top12(x);
    let topy = top12(y);
    if topx.wrapping_sub(0x001) >= 0x7ff - 0x001
        || (topy & 0x7ff).wrapping_sub(0x3be) >= 0x43e - 0x3be
    {
        if zeroinfnan(iy) {
            if (iy << 1) == 0 {
                return 1.0;
            }
            if ix == u64_of(1.0) {
                return 1.0;
            }
            if (ix << 1) > (u64_of(f64::INFINITY) << 1) || (iy << 1) > (u64_of(f64::INFINITY) << 1)
            {
                return x + y;
            }
            if (ix << 1) == (u64_of(1.0) << 1) {
                return 1.0;
            }
            if ((ix << 1) < (u64_of(1.0) << 1)) == (iy >> 63 == 0) {
                return 0.0;
            }
            return y * y;
        }
        if zeroinfnan(ix) {
            let mut x2 = x * x;
            if ix >> 63 != 0 && checkint(iy) == 1 {
                x2 = -x2;
                sign_bias = 1;
            }
            if (ix << 1) == 0 && iy >> 63 != 0 {
                return divzero(sign_bias != 0);
            }
            return if iy >> 63 != 0 { 1.0 / x2 } else { x2 };
        }
        if ix >> 63 != 0 {
            let yint = checkint(iy);
            if yint == 0 {
                return invalid(x);
            }
            if yint == 1 {
                sign_bias = SIGN_BIAS;
            }
            ix &= 0x7fff_ffff_ffff_ffff;
            topx &= 0x7ff;
        }
        if (topy & 0x7ff).wrapping_sub(0x3be) >= 0x43e - 0x3be {
            if ix == u64_of(1.0) {
                return 1.0;
            }
            if (topy & 0x7ff) < 0x3be {
                return if ix > u64_of(1.0) { 1.0 + y } else { 1.0 - y };
            }
            return if (ix > u64_of(1.0)) == (topy < 0x800) {
                oflow(false)
            } else {
                uflow(false)
            };
        }
        if topx == 0 {
            ix = u64_of(x * hf("0x1p52"));
            ix &= 0x7fff_ffff_ffff_ffff;
            ix = ix.wrapping_sub(52 << 52);
        }
    }
    let (hi, lo) = log_inline::<FMA>(ix);
    let (ehi, elo);
    if FMA {
        ehi = y * hi;
        elo = y.mul_add(lo, y.mul_add(hi, -ehi));
    } else {
        let yhi = of_u64(iy & (u64::MAX << 27));
        let ylo = y - yhi;
        let lhi = of_u64(u64_of(hi) & (u64::MAX << 27));
        let llo = hi - lhi + lo;
        ehi = yhi * lhi;
        elo = ylo * lhi + y * llo;
    }
    exp_inline::<FMA>(ehi, elo, sign_bias)
}

// Rust guideline compliant 2026-05-18
