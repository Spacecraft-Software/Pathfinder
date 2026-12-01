// SPDX-FileCopyrightText: 2001-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `asin` and `acos` (`dbl-64/e_asin.c`, `uasncs.h`, `asincos.tbl`,
//! `root.tbl`, `powtwo.tbl`): IBM's Accurate Mathematical Library in glibc,
//! with their FMA build ([`mla`] marks what GCC fuses there).

use crate::bits::{hi, lo, mla, words};
use crate::tables::{ASNCS, INROOT, POWTWO};

const F1: f64 = 1.66666666666664110590506577996662E-01;
const F2: f64 = 7.50000000026122686814431784722623E-02;
const F3: f64 = 4.46428561421059750978517350006940E-02;
const F4: f64 = 3.03821268582119319911193410625235E-02;
const F5: f64 = 2.23551211026525610742786300334557E-02;
const F6: f64 = 1.81382903404565056280372531963613E-02;
const T24: f64 = 16777216.0;
const T27: f64 = 134217728.0;
const RT0: f64 = 9.99999999859990725855365213134618E-01;
const RT1: f64 = 4.99999999495955425917856814202739E-01;
const RT2: f64 = 3.75017500867345182581453026130850E-01;
const RT3: f64 = 3.12523626554518656309172508769531E-01;
const HP0: f64 = words(0x3ff9_21fb, 0x5444_2d18);
const HP1: f64 = words(0x3c91_a626, 0x3314_5c07);

/// `(((((f6 * z + f5) * z + f4) * z + f3) * z + f2) * z + f1)`.
fn poly_f<const FMA: bool>(z: f64) -> f64 {
    let y = mla::<FMA>(F6, z, F5);
    let y = mla::<FMA>(y, z, F4);
    let y = mla::<FMA>(y, z, F3);
    let y = mla::<FMA>(y, z, F2);
    mla::<FMA>(y, z, F1)
}

/// The table cases: the interval of `|x|` starting at `asncs[n]`, a
/// polynomial of `len` coefficients; `t` and the base value `asncs[n + 3 +
/// len]`.
fn table<const FMA: bool>(ax: f64, n: usize, len: usize) -> (f64, f64) {
    let c = |i: usize| ASNCS[n + i];
    let xx = ax - c(0);
    let mut acc = c(1 + len);
    for j in (2..=len).rev() {
        acc = mla::<FMA>(xx, acc, c(j));
    }
    let p = mla::<FMA>(xx * xx, acc, c(2 + len));
    // `t = asncs[n + 1] * xx; t += p;`: fused.
    let t = mla::<FMA>(c(1), xx, p);
    (t, c(3 + len))
}

/// Which table case `k` (the high word of `|x|`) falls in: the start and
/// the polynomial's length.
fn interval(k: i32) -> Option<(usize, usize)> {
    Some(if k < 0x3fe0_0000 {
        let n = if k < 0x3fd0_0000 {
            11 * ((k & 0x000f_ffff) >> 15)
        } else {
            11 * ((k & 0x000f_ffff) >> 14) + 352
        };
        (n as usize, 5)
    } else if k < 0x3fe8_0000 {
        ((1056 + ((k & 0x000f_e000) >> 11) * 3) as usize, 6)
    } else if k < 0x3fed_8000 {
        ((992 + ((k & 0x000f_e000) >> 13) * 13) as usize, 7)
    } else if k < 0x3fee_8000 {
        ((884 + ((k & 0x000f_e000) >> 13) * 14) as usize, 8)
    } else if k < 0x3fef_0000 {
        ((768 + ((k & 0x000f_e000) >> 13) * 15) as usize, 9)
    } else {
        return None;
    })
}

/// The square root of `z` for `0.96875 <= |x| < 1`: `(c, t)` as far as
/// both functions go alike.
fn root<const FMA: bool>(z: f64) -> (f64, f64) {
    let k = hi(z);
    let t = INROOT[((k & 0x001f_ffff) >> 14) as usize] * POWTWO[(511 - (k >> 21)) as usize];
    let r = mla::<FMA>(-(t * t), z, 1.0);
    let t = t * mla::<FMA>(r, mla::<FMA>(r, mla::<FMA>(r, RT3, RT2), RT1), RT0);
    let c = t * z;
    (c, mla::<FMA>(-(0.5 * t), c, 1.5))
}

/// `__ieee754_asin`.
pub fn asin<const FMA: bool>(x: f64) -> f64 {
    let m = hi(x);
    let k = 0x7fff_ffff & m;
    if k < 0x3e50_0000 {
        return x;
    }
    if k < 0x3fc0_0000 {
        let x2 = x * x;
        return mla::<FMA>(poly_f::<FMA>(x2), x2 * x, x);
    }
    let ax = if m > 0 { x } else { -x };
    if let Some((n, len)) = interval(k) {
        let (t, base) = table::<FMA>(ax, n, len);
        let res = base + t;
        return if m > 0 { res } else { -res };
    }
    if k < 0x3ff0_0000 {
        let z = 0.5 * if m > 0 { 1.0 - x } else { 1.0 + x };
        let (c, h) = root::<FMA>(z);
        // `t = c * (…)` has one use, `t + y`: fused into it.
        let y = (c + T24) - T24;
        let cc = mla::<FMA>(-y, y, z) / mla::<FMA>(c, h, y);
        let p = poly_f::<FMA>(z) * z;
        let cor = mla::<FMA>(-(2.0 * (y + cc)), p, mla::<FMA>(-2.0, cc, HP1));
        let res1 = mla::<FMA>(-2.0, y, HP0);
        let res = res1 + cor;
        return if m > 0 { res } else { -res };
    }
    if k == 0x3ff0_0000 && lo(x) == 0 {
        return if m > 0 { HP0 } else { -HP0 };
    }
    (x - x) / (x - x)
}

/// `__ieee754_acos`.
pub fn acos<const FMA: bool>(x: f64) -> f64 {
    let m = hi(x);
    let k = 0x7fff_ffff & m;
    if k < 0x3c88_0000 {
        return HP0;
    }
    if k < 0x3fc0_0000 {
        let x2 = x * x;
        let r = HP0 - x;
        let cor = mla::<FMA>(-poly_f::<FMA>(x2), x2 * x, ((HP0 - r) - x) + HP1);
        return r + cor;
    }
    let ax = if m > 0 { x } else { -x };
    if let Some((n, len)) = interval(k) {
        let (t, base) = table::<FMA>(ax, n, len);
        let y = if m > 0 { HP0 - base } else { HP0 + base };
        let t = if m > 0 { HP1 - t } else { HP1 + t };
        return y + t;
    }
    if k < 0x3ff0_0000 {
        let z = 0.5 * if m > 0 { 1.0 - x } else { 1.0 + x };
        let (c, h) = root::<FMA>(z);
        let y = mla::<FMA>(-T27, c, mla::<FMA>(T27, c, c));
        let cc = mla::<FMA>(-y, y, z) / mla::<FMA>(c, h, y);
        let p = poly_f::<FMA>(z) * z;
        // Both arms compute `(y + cc) * p`: GCC hoists it above the test,
        // and a product used in two blocks is fused in neither.
        let pc = p * (y + cc);
        if m < 0 {
            let cor = (HP1 - cc) - pc;
            let res1 = HP0 - y;
            let res = res1 + cor;
            return res + res;
        }
        let cor = cc + pc;
        let res = y + cor;
        return res + res;
    }
    if k == 0x3ff0_0000 && lo(x) == 0 {
        return if m > 0 { 0.0 } else { 2.0 * HP0 };
    }
    (x - x) / (x - x)
}

// Rust guideline compliant 2026-05-18
