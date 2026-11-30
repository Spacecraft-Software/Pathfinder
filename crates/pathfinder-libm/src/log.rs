// SPDX-FileCopyrightText: 2018-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `log` and `log2` (`dbl-64/e_log.c`, `e_log2.c`): Arm's code in glibc,
//! with its FMA build, where `__FP_FAST_FMA` picks other code and GCC
//! fuses every product whose only uses are additions ([`mla`]).

use crate::bits::{mla, of_u64, u64_of};
use crate::hex::hf;
use crate::tables::{
    LOG_LN2HI, LOG_LN2LO, LOG_POLY, LOG_POLY1, LOG_TAB, LOG_TAB2, LOG2_INVLN2HI, LOG2_INVLN2LO,
    LOG2_POLY, LOG2_POLY1, LOG2_TAB, LOG2_TAB2,
};

/// `__math_divzero`: an infinity of the sign, as `±1 / 0`.
pub(crate) fn divzero(sign: bool) -> f64 {
    (if sign { -1.0 } else { 1.0 }) / 0.0
}

/// `__math_invalid`: a NaN, as `(x - x) / (x - x)`.
pub(crate) fn invalid(x: f64) -> f64 {
    (x - x) / (x - x)
}

/// `top16`.
fn top16(x: f64) -> u32 {
    (u64_of(x) >> 48) as u32
}

/// `__log`.
pub fn log<const FMA: bool>(x: f64) -> f64 {
    const N: u64 = 128;
    const OFF: u64 = 0x3fe6_0000_0000_0000;
    let b = LOG_POLY1;
    let a = LOG_POLY;
    let mut ix = u64_of(x);
    let top = top16(x);
    let lo_bound = u64_of(1.0 - hf("0x1p-4"));
    let hi_bound = u64_of(1.0 + hf("0x1.09p-4"));
    if ix.wrapping_sub(lo_bound) < hi_bound - lo_bound {
        if ix == u64_of(1.0) {
            return 0.0;
        }
        let r = x - 1.0;
        let r2 = r * r;
        let r3 = r * r2;
        let inner = mla::<FMA>(r3, b[10], mla::<FMA>(r2, b[9], mla::<FMA>(r, b[8], b[7])));
        let mid = mla::<FMA>(r3, inner, mla::<FMA>(r2, b[6], mla::<FMA>(r, b[5], b[4])));
        // `y = r3 * (…)` has one use, `y += lo`: fused into it below.
        let p = mla::<FMA>(r3, mid, mla::<FMA>(r2, b[3], mla::<FMA>(r, b[2], b[1])));
        // `w = r * 0x1p27` and `rhi * rhi * B[0]` are exact, so fusing
        // them changes nothing; `B[0] * rlo * (rhi + r)` is fused into
        // `lo +=`.
        let w = r * hf("0x1p27");
        let rhi = r + w - w;
        let rlo = r - rhi;
        let w = rhi * rhi * b[0];
        let hi = r + w;
        let mut lo = r - hi + w;
        lo = mla::<FMA>(b[0] * rlo, rhi + r, lo);
        let y = mla::<FMA>(r3, p, lo);
        return y + hi;
    }
    if top.wrapping_sub(0x0010) >= 0x7ff0 - 0x0010 {
        if ix.wrapping_mul(2) == 0 {
            return divzero(true);
        }
        if ix == u64_of(f64::INFINITY) {
            return x;
        }
        if top & 0x8000 != 0 || top & 0x7ff0 == 0x7ff0 {
            return invalid(x);
        }
        ix = u64_of(x * hf("0x1p52"));
        ix = ix.wrapping_sub(52 << 52);
    }
    let tmp = ix.wrapping_sub(OFF);
    let i = ((tmp >> (52 - 7)) % N) as usize;
    let k = (tmp as i64) >> 52;
    let iz = ix.wrapping_sub(tmp & (0xfff << 52));
    let invc = LOG_TAB[2 * i];
    let logc = LOG_TAB[2 * i + 1];
    let z = of_u64(iz);
    let r = if FMA {
        z.mul_add(invc, -1.0)
    } else {
        (z - LOG_TAB2[2 * i] - LOG_TAB2[2 * i + 1]) * invc
    };
    let kd = k as f64;
    let w = mla::<FMA>(kd, LOG_LN2HI, logc);
    let hi = w + r;
    let lo = mla::<FMA>(kd, LOG_LN2LO, w - hi + r);
    let r2 = r * r;
    let p = mla::<FMA>(r2, mla::<FMA>(r, a[4], a[3]), mla::<FMA>(r, a[2], a[1]));
    mla::<FMA>(r * r2, p, mla::<FMA>(r2, a[0], lo)) + hi
}

/// `__log2`.
pub fn log2<const FMA: bool>(x: f64) -> f64 {
    const N: u64 = 64;
    const OFF: u64 = 0x3fe6_0000_0000_0000;
    let b = LOG2_POLY1;
    let a = LOG2_POLY;
    let mut ix = u64_of(x);
    let top = top16(x);
    let lo_bound = u64_of(1.0 - hf("0x1.5b51p-5"));
    let hi_bound = u64_of(1.0 + hf("0x1.6ab2p-5"));
    if ix.wrapping_sub(lo_bound) < hi_bound - lo_bound {
        if ix == u64_of(1.0) {
            return 0.0;
        }
        let r = x - 1.0;
        let (hi, mut lo);
        if FMA {
            hi = r * LOG2_INVLN2HI;
            lo = r.mul_add(LOG2_INVLN2LO, r.mul_add(LOG2_INVLN2HI, -hi));
        } else {
            let rhi = of_u64(u64_of(r) & (u64::MAX << 32));
            let rlo = r - rhi;
            hi = rhi * LOG2_INVLN2HI;
            lo = rlo * LOG2_INVLN2HI + r * LOG2_INVLN2LO;
        }
        let r2 = r * r;
        let r4 = r2 * r2;
        // `p = r2 * (B[0] + r * B[1])` has two uses, both additions.
        let pb = mla::<FMA>(r, b[1], b[0]);
        let y = mla::<FMA>(r2, pb, hi);
        lo += mla::<FMA>(r2, pb, hi - y);
        let q1 = mla::<FMA>(r2, mla::<FMA>(r, b[5], b[4]), mla::<FMA>(r, b[3], b[2]));
        let q2 = mla::<FMA>(r2, mla::<FMA>(r, b[9], b[8]), mla::<FMA>(r, b[7], b[6]));
        lo = mla::<FMA>(r4, mla::<FMA>(r4, q2, q1), lo);
        return y + lo;
    }
    if top.wrapping_sub(0x0010) >= 0x7ff0 - 0x0010 {
        if ix.wrapping_mul(2) == 0 {
            return divzero(true);
        }
        if ix == u64_of(f64::INFINITY) {
            return x;
        }
        if top & 0x8000 != 0 || top & 0x7ff0 == 0x7ff0 {
            return invalid(x);
        }
        ix = u64_of(x * hf("0x1p52"));
        ix = ix.wrapping_sub(52 << 52);
    }
    let tmp = ix.wrapping_sub(OFF);
    let i = ((tmp >> (52 - 6)) % N) as usize;
    let k = (tmp as i64) >> 52;
    let iz = ix.wrapping_sub(tmp & (0xfff << 52));
    let invc = LOG2_TAB[2 * i];
    let logc = LOG2_TAB[2 * i + 1];
    let z = of_u64(iz);
    let kd = k as f64;
    let (r, t1, t2);
    if FMA {
        r = z.mul_add(invc, -1.0);
        t1 = r * LOG2_INVLN2HI;
        t2 = r.mul_add(LOG2_INVLN2LO, r.mul_add(LOG2_INVLN2HI, -t1));
    } else {
        r = (z - LOG2_TAB2[2 * i] - LOG2_TAB2[2 * i + 1]) * invc;
        let rhi = of_u64(u64_of(r) & (u64::MAX << 32));
        let rlo = r - rhi;
        t1 = rhi * LOG2_INVLN2HI;
        t2 = rlo * LOG2_INVLN2HI + r * LOG2_INVLN2LO;
    }
    let t3 = kd + logc;
    let hi = t3 + t1;
    let lo = t3 - hi + t1 + t2;
    let r2 = r * r;
    let r4 = r2 * r2;
    let p = mla::<FMA>(
        r4,
        mla::<FMA>(r, a[5], a[4]),
        mla::<FMA>(r2, mla::<FMA>(r, a[3], a[2]), mla::<FMA>(r, a[1], a[0])),
    );
    mla::<FMA>(r2, p, lo) + hi
}

// Rust guideline compliant 2026-05-18
