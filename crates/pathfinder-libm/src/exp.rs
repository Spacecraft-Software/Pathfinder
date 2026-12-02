// SPDX-FileCopyrightText: 2018-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `exp`, `exp2` and `exp10` (`dbl-64/e_exp.c`, `e_exp2.c`, `e_exp10.c`):
//! Arm's code in glibc.
//!
//! glibc builds `exp` a second time with `-mfma -mavx2`; there GCC fuses
//! every product whose only uses are additions, which [`mla`] marks. `exp2`
//! and `exp10` have one build.

use crate::bits::{mla, of_u64, top12, u64_of};
use crate::hex::hf;
use crate::tables::{
    EXP_EXP2_POLY, EXP_EXP2_SHIFT, EXP_EXP10_POLY, EXP_INVLN2N, EXP_INVLOG10_2N, EXP_NEGLN2HIN,
    EXP_NEGLN2LON, EXP_NEGLOG10_2HIN, EXP_NEGLOG10_2LON, EXP_POLY, EXP_SHIFT, EXP_TAB,
};

const N: u64 = 128;
const TABLE_BITS: u32 = 7;

/// `__math_oflow`: an infinity of the sign, as `0x1p769 * 0x1p769`.
pub(crate) fn oflow(sign: bool) -> f64 {
    let y = hf("0x1p769");
    (if sign { -y } else { y }) * y
}

/// `__math_uflow`: a zero of the sign, as `0x1p-767 * 0x1p-767`.
pub(crate) fn uflow(sign: bool) -> f64 {
    let y = hf("0x1p-767");
    (if sign { -y } else { y }) * y
}

/// `specialcase` of `e_exp.c`: `scale * (1 + tmp)` near overflow or in
/// the subnormal range.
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
    if y < 1.0 {
        let mut lo = scale - y + scale * tmp;
        let hi = 1.0 + y;
        lo = 1.0 - hi + y + lo;
        y = (hi + lo) - 1.0;
        if y == 0.0 {
            y = 0.0;
        }
    }
    hf("0x1p-1022") * y
}

/// `__exp`.
pub fn exp<const FMA: bool>(x: f64) -> f64 {
    let mut abstop = top12(x) & 0x7ff;
    if abstop.wrapping_sub(top12(hf("0x1p-54"))) >= top12(512.0) - top12(hf("0x1p-54")) {
        if abstop.wrapping_sub(top12(hf("0x1p-54"))) >= 0x8000_0000 {
            return 1.0 + x;
        }
        if abstop >= top12(1024.0) {
            if u64_of(x) == u64_of(f64::NEG_INFINITY) {
                return 0.0;
            }
            if abstop >= top12(f64::INFINITY) {
                return 1.0 + x;
            }
            return if u64_of(x) >> 63 != 0 {
                uflow(false)
            } else {
                oflow(false)
            };
        }
        abstop = 0;
    }
    // z = InvLn2N * x has one use, `z + Shift`: fused in the FMA build.
    let mut kd = mla::<FMA>(EXP_INVLN2N, x, EXP_SHIFT);
    let ki = u64_of(kd);
    kd -= EXP_SHIFT;
    let r = mla::<FMA>(kd, EXP_NEGLN2LON, mla::<FMA>(kd, EXP_NEGLN2HIN, x));
    let idx = (2 * (ki % N)) as usize;
    let top = ki << (52 - TABLE_BITS);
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

/// `specialcase` of `e_exp2.c`.
fn special2(tmp: f64, mut sbits: u64, ki: u64) -> f64 {
    if ki & 0x8000_0000 == 0 {
        sbits = sbits.wrapping_sub(1 << 52);
        let scale = of_u64(sbits);
        return 2.0 * (scale + scale * tmp);
    }
    sbits = sbits.wrapping_add(1022 << 52);
    let scale = of_u64(sbits);
    let mut y = scale + scale * tmp;
    if y < 1.0 {
        let mut lo = scale - y + scale * tmp;
        let hi = 1.0 + y;
        lo = 1.0 - hi + y + lo;
        y = (hi + lo) - 1.0;
        if y == 0.0 {
            y = 0.0;
        }
    }
    hf("0x1p-1022") * y
}

/// `__exp2`.
pub fn exp2(x: f64) -> f64 {
    let mut abstop = top12(x) & 0x7ff;
    if abstop.wrapping_sub(top12(hf("0x1p-54"))) >= top12(512.0) - top12(hf("0x1p-54")) {
        if abstop.wrapping_sub(top12(hf("0x1p-54"))) >= 0x8000_0000 {
            return 1.0 + x;
        }
        if abstop >= top12(1024.0) {
            if u64_of(x) == u64_of(f64::NEG_INFINITY) {
                return 0.0;
            }
            if abstop >= top12(f64::INFINITY) {
                return 1.0 + x;
            }
            if u64_of(x) >> 63 == 0 {
                return oflow(false);
            } else if u64_of(x) >= u64_of(-1075.0) {
                return uflow(false);
            }
        }
        if (u64_of(x) << 1) > (u64_of(928.0) << 1) {
            abstop = 0;
        }
    }
    let mut kd = x + EXP_EXP2_SHIFT;
    let ki = u64_of(kd);
    kd -= EXP_EXP2_SHIFT;
    let r = x - kd;
    let idx = (2 * (ki % N)) as usize;
    let top = ki << (52 - TABLE_BITS);
    let tail = of_u64(EXP_TAB[idx]);
    let sbits = EXP_TAB[idx + 1].wrapping_add(top);
    let r2 = r * r;
    let [c1, c2, c3, c4, c5] = EXP_EXP2_POLY;
    let tmp = tail + r * c1 + r2 * (c2 + r * c3) + r2 * r2 * (c4 + r * c5);
    if abstop == 0 {
        return special2(tmp, sbits, ki);
    }
    let scale = of_u64(sbits);
    scale + scale * tmp
}

/// `special_case` of `e_exp10.c`.
fn special10(mut sbits: u64, tmp: f64, ki: u64) -> f64 {
    if ki.wrapping_sub(1 << 16) < 0x8000_0000 {
        sbits = sbits.wrapping_sub(1 << 52);
        let scale = of_u64(sbits);
        return 2.0 * (scale + scale * tmp);
    }
    sbits = sbits.wrapping_add(1022 << 52);
    let scale = of_u64(sbits);
    let mut y = scale + scale * tmp;
    if y < 1.0 {
        let mut lo = scale - y + scale * tmp;
        let hi = 1.0 + y;
        lo = 1.0 - hi + y + lo;
        y = (hi + lo) - 1.0;
        if y == 0.0 {
            y = 0.0;
        }
    }
    hf("0x1p-1022") * y
}

/// `__exp10`.
pub fn exp10(x: f64) -> f64 {
    const SMALL_TOP: u32 = 0x3c6;
    const THRESH: u32 = 0x41;
    let ix = u64_of(x);
    let mut abstop = ((ix >> 52) & 0x7ff) as u32;
    if abstop.wrapping_sub(SMALL_TOP) >= THRESH {
        if abstop.wrapping_sub(SMALL_TOP) >= 0x8000_0000 {
            return x + 1.0;
        }
        if abstop == 0x7ff {
            return if ix == u64_of(f64::NEG_INFINITY) {
                0.0
            } else {
                x + 1.0
            };
        }
        if x >= hf("0x1.34413509f79ffp8") {
            return oflow(false);
        }
        if x < hf("-0x1.5ep+8") {
            return uflow(false);
        }
        abstop = 0;
    }
    let z = EXP_INVLOG10_2N * x;
    let mut kd = z + EXP_SHIFT;
    kd -= EXP_SHIFT;
    let ki = kd as i64;
    let mut r = x;
    r = EXP_NEGLOG10_2HIN * kd + r;
    r = EXP_NEGLOG10_2LON * kd + r;
    let e = (ki as u64) << (52 - TABLE_BITS);
    let i = ((ki as u64 & (N - 1)) * 2) as usize;
    let u = EXP_TAB[i + 1];
    let sbits = u.wrapping_add(e);
    let tail = of_u64(EXP_TAB[i]);
    let r2 = r * r;
    let c = EXP_EXP10_POLY;
    let p = c[0] + r * c[1];
    let mut y = c[2] + r * c[3];
    y += r2 * c[4];
    y = p + r2 * y;
    y = tail + y * r;
    if abstop == 0 {
        return special10(sbits, y, ki as u64);
    }
    let s = of_u64(sbits);
    s * y + s
}

// Rust guideline compliant 2026-05-18
