// SPDX-FileCopyrightText: 2001-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `sin` and `cos` (`dbl-64/s_sin.c`, `branred.c`): IBM's Accurate
//! Mathematical Library in glibc, with its FMA build.
//!
//! `do_sin`, `do_cos` and the reduction are inlined into each build of
//! `__sin` and `__cos`, so the FMA build fuses them where GCC can
//! ([`mla`]); `__branred`, for arguments past 105 414 350, has one build.

use crate::bits::{hi, lo, mla, words};
use crate::hex::hf;
use crate::tables::SINCOSTAB;

const S1: f64 = hf("-0x1.5555555555555p-3");
const S2: f64 = hf("0x1.1111111110ECEp-7");
const S3: f64 = hf("-0x1.A01A019DB08B8p-13");
const S4: f64 = hf("0x1.71DE27B9A7ED9p-19");
const S5: f64 = hf("-0x1.ADDFFC2FCDF59p-26");
const BIG: f64 = hf("0x1.8000000000000p45");
const HP0: f64 = hf("0x1.921FB54442D18p0");
const HP1: f64 = hf("0x1.1A62633145C07p-54");
const MP1: f64 = hf("0x1.921FB58000000p0");
const MP2: f64 = hf("-0x1.DDE973C000000p-27");
const PP3: f64 = hf("-0x1.CB3B398000000p-55");
const PP4: f64 = hf("-0x1.d747f23e32ed7p-83");
const HPINV: f64 = hf("0x1.45F306DC9C883p-1");
const TOINT: f64 = hf("0x1.8000000000000p52");

const SN3: f64 = -1.66666666666664880952546298448555E-01;
const SN5: f64 = 8.33333214285722277379541354343671E-03;
const CS2: f64 = 4.99999999999999999999950396842453E-01;
const CS4: f64 = -4.16666666666664434524222570944589E-02;
const CS6: f64 = 1.38888874007937613028114285595617E-03;

/// `SINCOS_TABLE_LOOKUP`: the entry `big + |x|`'s low word indexes.
fn lookup(u: f64) -> (f64, f64, f64, f64) {
    let k = (lo(u) << 2) as usize;
    (
        SINCOSTAB[k],
        SINCOSTAB[k + 1],
        SINCOSTAB[k + 2],
        SINCOSTAB[k + 3],
    )
}

/// `TAYLOR_SIN (xx, x, dx)`.
fn taylor_sin<const FMA: bool>(xx: f64, x: f64, dx: f64) -> f64 {
    let p2 = mla::<FMA>(mla::<FMA>(mla::<FMA>(S5, xx, S4), xx, S3), xx, S2);
    // `POLYNOMIAL2 (xx) + s1`: the product by `xx` is fused into it.
    let poly = mla::<FMA>(p2, xx, S1);
    // `poly * x - 0.5 * dx`: the first product is the one fused.
    let t = mla::<FMA>(mla::<FMA>(poly, x, -(0.5 * dx)), xx, dx);
    x + t
}

/// `do_cos`.
fn do_cos<const FMA: bool>(x: f64, mut dx: f64) -> f64 {
    if x < 0.0 {
        dx = -dx;
    }
    let u = BIG + x.abs();
    let x = x.abs() - (u - BIG) + dx;
    let xx = x * x;
    let s = mla::<FMA>(x * xx, mla::<FMA>(xx, SN5, SN3), x);
    let c = xx * mla::<FMA>(xx, mla::<FMA>(xx, CS6, CS4), CS2);
    let (sn, ssn, cs, ccs) = lookup(u);
    let cor = mla::<FMA>(-sn, s, mla::<FMA>(-cs, c, mla::<FMA>(-s, ssn, ccs)));
    cs + cor
}

/// `do_sin`.
fn do_sin<const FMA: bool>(x: f64, mut dx: f64) -> f64 {
    let xold = x;
    if x.abs() < 0.126 {
        return taylor_sin::<FMA>(x * x, x, dx);
    }
    if x <= 0.0 {
        dx = -dx;
    }
    let u = BIG + x.abs();
    let x = x.abs() - (u - BIG);
    let xx = x * x;
    let s = x + mla::<FMA>(x * xx, mla::<FMA>(xx, SN5, SN3), dx);
    // `x * dx + xx * (…)`: `x * dx` comes first, so it is the one fused.
    let q = xx * mla::<FMA>(xx, mla::<FMA>(xx, CS6, CS4), CS2);
    let c = if FMA { x.mul_add(dx, q) } else { x * dx + q };
    let (sn, ssn, cs, ccs) = lookup(u);
    let cor = mla::<FMA>(cs, s, mla::<FMA>(-sn, c, mla::<FMA>(s, ccs, ssn)));
    (sn + cor).copysign(xold)
}

/// `reduce_sincos`: `x` less a multiple of pi/2, as `a + da`, and the
/// multiple mod 4.
fn reduce<const FMA: bool>(x: f64) -> (i32, f64, f64) {
    let t = mla::<FMA>(x, HPINV, TOINT);
    let xn = t - TOINT;
    let y = mla::<FMA>(-xn, MP2, mla::<FMA>(-xn, MP1, x));
    let n = (lo(t) & 3) as i32;
    // Each `t1` has two uses, both subtractions: fused into each.
    let t2 = mla::<FMA>(-xn, PP3, y);
    let mut db = mla::<FMA>(-xn, PP3, y - t2);
    let b = mla::<FMA>(-xn, PP4, t2);
    db += mla::<FMA>(-xn, PP4, t2 - b);
    (n, b, db)
}

/// `do_sincos`.
fn do_sincos<const FMA: bool>(a: f64, da: f64, n: i32) -> f64 {
    let r = if n & 1 != 0 {
        do_cos::<FMA>(a, da)
    } else {
        do_sin::<FMA>(a, da)
    };
    if n & 2 != 0 { -r } else { r }
}

/// `__sin`.
pub fn sin<const FMA: bool>(x: f64) -> f64 {
    let k = hi(x) & 0x7fff_ffff;
    if k < 0x3e50_0000 {
        x
    } else if k < 0x3feb_6000 {
        do_sin::<FMA>(x, 0.0)
    } else if k < 0x4003_68fd {
        let t = HP0 - x.abs();
        do_cos::<FMA>(t, HP1).copysign(x)
    } else if k < 0x4199_21fb {
        let (n, a, da) = reduce::<FMA>(x);
        do_sincos::<FMA>(a, da, n)
    } else if k < 0x7ff0_0000 {
        let (n, a, da) = branred(x);
        do_sincos::<FMA>(a, da, n)
    } else {
        x / x
    }
}

/// `__cos`.
pub fn cos<const FMA: bool>(x: f64) -> f64 {
    let k = hi(x) & 0x7fff_ffff;
    if k < 0x3e40_0000 {
        1.0
    } else if k < 0x3feb_6000 {
        do_cos::<FMA>(x, 0.0)
    } else if k < 0x4003_68fd {
        let y = HP0 - x.abs();
        let a = y + HP1;
        let da = (y - a) + HP1;
        do_sin::<FMA>(a, da)
    } else if k < 0x4199_21fb {
        let (n, a, da) = reduce::<FMA>(x);
        do_sincos::<FMA>(a, da, n + 1)
    } else if k < 0x7ff0_0000 {
        let (n, a, da) = branred(x);
        do_sincos::<FMA>(a, da, n + 1)
    } else {
        x / x
    }
}

/// `__sincos` (`s_sincos.c`, which includes `s_sin.c`): between 0.855469
/// and 2.426265 its sine is `do_cos` of the split `pi/2 - |x|`, not
/// `__sin`'s, so the two can differ.
pub fn sincos<const FMA: bool>(x: f64) -> (f64, f64) {
    let k = hi(x) & 0x7fff_ffff;
    if k < 0x4003_68fd {
        if k < 0x3e40_0000 {
            return (x, 1.0);
        }
        if k < 0x3feb_6000 {
            return (do_sin::<FMA>(x, 0.0), do_cos::<FMA>(x, 0.0));
        }
        let y = HP0 - x.abs();
        let a = y + HP1;
        let da = (y - a) + HP1;
        return (do_cos::<FMA>(a, da).copysign(x), do_sin::<FMA>(a, da));
    }
    if k < 0x7ff0_0000 {
        let (n, mut a, mut da) = if k < 0x4199_21fb {
            reduce::<FMA>(x)
        } else {
            branred(x)
        };
        let n = n & 3;
        if n == 1 || n == 2 {
            a = -a;
            da = -da;
        }
        let s = do_sin::<FMA>(a, da);
        let xx = do_cos::<FMA>(a, da);
        let c = if n & 2 != 0 { -xx } else { xx };
        // For odd `n` the two results swap places.
        return if n & 1 != 0 { (c, s) } else { (s, c) };
    }
    (x / x, x / x)
}

/// `__branred` (`branred.c`): `x` less a multiple of pi/2 to 136 bits, as
/// `a + aa`, and the multiple mod 4. One build.
pub fn branred(x: f64) -> (i32, f64, f64) {
    const TOVERP: [f64; 75] = [
        10680707.0, 7228996.0, 1387004.0, 2578385.0, 16069853.0, 12639074.0, 9804092.0, 4427841.0,
        16666979.0, 11263675.0, 12935607.0, 2387514.0, 4345298.0, 14681673.0, 3074569.0,
        13734428.0, 16653803.0, 1880361.0, 10960616.0, 8533493.0, 3062596.0, 8710556.0, 7349940.0,
        6258241.0, 3772886.0, 3769171.0, 3798172.0, 8675211.0, 12450088.0, 3874808.0, 9961438.0,
        366607.0, 15675153.0, 9132554.0, 7151469.0, 3571407.0, 2607881.0, 12013382.0, 4155038.0,
        6285869.0, 7677882.0, 13102053.0, 15825725.0, 473591.0, 9065106.0, 15363067.0, 6271263.0,
        9264392.0, 5636912.0, 4652155.0, 7056368.0, 13614112.0, 10155062.0, 1944035.0, 9527646.0,
        15080200.0, 6658437.0, 6231200.0, 6832269.0, 16767104.0, 5075751.0, 3212806.0, 1398474.0,
        7579849.0, 6349435.0, 12618859.0, 4703257.0, 12806093.0, 14477321.0, 2786137.0, 12875403.0,
        9837734.0, 14528324.0, 13719321.0, 343717.0,
    ];
    const SPLIT: f64 = 134217729.0;
    let t576 = words(0x63f0_0000, 0);
    let tm600 = words(0x1a70_0000, 0);
    let tm24 = words(0x3e70_0000, 0);
    let big = words(0x4338_0000, 0);
    let big1 = words(0x4358_0000, 0);
    let hp0 = words(0x3ff9_21fb, 0x5444_2d18);
    let hp1 = words(0x3c91_a626, 0x3314_5c07);
    let mp1 = words(0x3ff9_21fb, 0x5800_0000);
    let mp2 = words(0xbe4d_de97_u32 as i32, 0x4000_0000);

    let x = x * tm600;
    let t = x * SPLIT;
    let x1 = t - (t - x);
    let x2 = x - x1;
    // The same steps for each half: (sum, b, bb).
    let half = |xi: f64| -> (f64, f64, f64) {
        let mut sum = 0.0;
        let mut k = (hi(xi) >> 20) & 2047;
        k = (k - 450) / 24;
        if k < 0 {
            k = 0;
        }
        let mut gor = words(hi(t576) - ((k * 24) << 20), lo(t576));
        let mut r = [0.0; 6];
        for (i, ri) in r.iter_mut().enumerate() {
            *ri = xi * TOVERP[k as usize + i] * gor;
            gor *= tm24;
        }
        for ri in &mut r[..3] {
            let s = (*ri + big) - big;
            sum += s;
            *ri -= s;
        }
        let mut t = 0.0;
        for i in 0..6 {
            t += r[5 - i];
        }
        let mut bb = (((((r[0] - t) + r[1]) + r[2]) + r[3]) + r[4]) + r[5];
        let s = (t + big) - big;
        sum += s;
        t -= s;
        let b = t + bb;
        bb = (t - b) + bb;
        let s = (sum + big1) - big1;
        sum -= s;
        (sum, b, bb)
    };
    let (sum1, b1, bb1) = half(x1);
    let (sum2, b2, bb2) = half(x2);
    let mut sum = sum1 + sum2;
    let mut b = b1 + b2;
    let bb = if b1.abs() > b2.abs() {
        (b1 - b) + b2
    } else {
        (b2 - b) + b1
    };
    if b > 0.5 {
        b -= 1.0;
        sum += 1.0;
    } else if b < -0.5 {
        b += 1.0;
        sum -= 1.0;
    }
    let s = b + (bb + bb1 + bb2);
    let t = ((b - s) + bb) + (bb1 + bb2);
    let b = s * SPLIT;
    let t1 = b - (b - s);
    let t2 = s - t1;
    let b = s * hp0;
    let bb = (((t1 * mp1 - b) + t1 * mp2) + t2 * mp1) + (t2 * mp2 + s * hp1 + t * hp0);
    let s = b + bb;
    let t = (b - s) + bb;
    ((sum as i32) & 3, s, t)
}

// Rust guideline compliant 2026-05-18
