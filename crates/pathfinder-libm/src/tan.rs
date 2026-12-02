// SPDX-FileCopyrightText: 2001-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `tan` (`dbl-64/s_tan.c`, `utan.h`, `utan.tbl`): IBM's Accurate
//! Mathematical Library in glibc, with its FMA build. There `dla.h`'s
//! exact product (`MUL12`) is an FMA instead of Dekker's splitting, and
//! GCC fuses the rest where it can ([`mla`]).

use crate::bits::{lo, mla, words};
use crate::sin::branred;
use crate::tables::UTAN_XFG;

const D3: f64 = words(0x3fd5_5555, 0x5555_5555);
const D5: f64 = words(0x3fc1_1111, 0x1111_07c6);
const D7: f64 = words(0x3fab_a1ba, 0x1cdb_8745);
const D9: f64 = words(0x3f96_64ed, 0x49cf_c666);
const D11: f64 = words(0x3f82_385a, 0x3cf2_e4ea);
const E0: f64 = words(0x3fd5_5555, 0x5555_4dbd);
const E1: f64 = words(0x3fc1_1112, 0xe0a6_b45f_u32);
const MFFTNHF: f64 = words(0xc02f_0000_u32 as i32, 0);
const G1: f64 = words(0x3e4b_096c, 0);
const G2: f64 = words(0x3faf_212d, 0);
const G3: f64 = words(0x3fe9_2f1a, 0);
const G4: f64 = words(0x4039_0000, 0);
const G5: f64 = words(0x4197_d784, 0);
const GY2: f64 = words(0x3faf_212d, 0);
const MP1: f64 = words(0x3ff9_21fb, 0x5800_0000);
const MP2: f64 = words(0xbe4d_de97_u32 as i32, 0x3c00_0000);
const MP3: f64 = words(0xbc8c_b3b3_u32 as i32, 0x99d7_47f2);
const PP3: f64 = words(0xbc8c_b3b3_u32 as i32, 0x9800_0000);
const PP4: f64 = words(0xbacd_747f_u32 as i32, 0x23e3_2ed7);
const HPINV: f64 = words(0x3fe4_5f30, 0x6dc9_c883);
const TOINT: f64 = words(0x4338_0000, 0);

/// `dla.h`'s `CN`, Dekker's splitting constant.
const CN: f64 = 134217729.0;

/// `EADD`: `x + y` as a sum and its error.
fn eadd(x: f64, y: f64) -> (f64, f64) {
    let z = x + y;
    let zz = if x.abs() > y.abs() {
        (x - z) + y
    } else {
        (y - z) + x
    };
    (z, zz)
}

/// `MUL12`: `x * y` exactly, as a product and its error.
pub(crate) fn mul12<const FMA: bool>(x: f64, y: f64) -> (f64, f64) {
    if FMA {
        let z = x * y;
        return (z, x.mul_add(y, -z));
    }
    let p = CN * x;
    let hx = (x - p) + p;
    let tx = x - hx;
    let p = CN * y;
    let hy = (y - p) + p;
    let ty = y - hy;
    let p = hx * hy;
    let q = hx * ty + tx * hy;
    let z = p + q;
    let zz = ((p - z) + q) + tx * ty;
    (z, zz)
}

/// `DIV2 (1.0, 0.0, b, db, …)`: `1 / (b + db)` as a sum.
fn recip2<const FMA: bool>(b: f64, db: f64) -> (f64, f64) {
    let c = 1.0 / b;
    let (u, uu) = mul12::<FMA>(c, b);
    let cc = mla::<FMA>(-c, db, ((1.0 - u) - uu) + 0.0) / b;
    let z = c + cc;
    (z, (c - z) + cc)
}

/// The polynomial of cases (II), (VI), (VIII) and (X), less the last step.
fn poly<const FMA: bool>(a2: f64) -> f64 {
    let t2 = mla::<FMA>(a2, D11, D9);
    let t2 = mla::<FMA>(a2, t2, D7);
    let t2 = mla::<FMA>(a2, t2, D5);
    mla::<FMA>(a2, t2, D3)
}

/// The table steps of cases (VII), (IX) and (XI).
fn table<const FMA: bool>(n: bool, ya: f64, yya: f64, sy: f64) -> f64 {
    let i = mla::<FMA>(256.0, ya, MFFTNHF) as i32 as usize;
    let z = (ya - UTAN_XFG[4 * i]) + yya;
    let z2 = z * z;
    let pz = mla::<FMA>(z * z2, mla::<FMA>(z2, E1, E0), z);
    let fi = UTAN_XFG[4 * i + 1];
    let gi = UTAN_XFG[4 * i + 2];
    if n {
        let t2 = pz * (fi + gi) / (fi + pz);
        let y = gi - t2;
        -sy * y
    } else {
        let t2 = pz * (gi + fi) / (gi - pz);
        let y = fi + t2;
        sy * y
    }
}

/// Cases (VI) to (XI), from the reduced `a + da`.
fn reduced<const FMA: bool>(n: bool, a: f64, da: f64) -> f64 {
    let (ya, yya, sy) = if a < 0.0 {
        (-a, -da, -1.0)
    } else {
        (a, da, 1.0)
    };
    if ya <= GY2 {
        let a2 = a * a;
        let t2 = mla::<FMA>(a * a2, poly::<FMA>(a2), da);
        if n {
            let (b, db) = eadd(a, t2);
            let (c, dc) = recip2::<FMA>(b, db);
            return -(c + dc);
        }
        return a + t2;
    }
    table::<FMA>(n, ya, yya, sy)
}

/// `__tan`.
pub fn tan<const FMA: bool>(x: f64) -> f64 {
    let ux = crate::bits::hi(x);
    if ux & 0x7ff0_0000 == 0x7ff0_0000 {
        return x - x;
    }
    let w = if x < 0.0 { -x } else { x };
    if w <= G1 {
        return x;
    }
    if w <= G2 {
        let x2 = x * x;
        return mla::<FMA>(poly::<FMA>(x2), x * x2, x);
    }
    if w <= G3 {
        let i = mla::<FMA>(256.0, w, MFFTNHF) as i32 as usize;
        let z = w - UTAN_XFG[4 * i];
        let z2 = z * z;
        let s = if x < 0.0 { -1.0 } else { 1.0 };
        let pz = mla::<FMA>(z * z2, mla::<FMA>(z2, E1, E0), z);
        let fi = UTAN_XFG[4 * i + 1];
        let gi = UTAN_XFG[4 * i + 2];
        let t2 = pz * (gi + fi) / (gi - pz);
        let y = fi + t2;
        return s * y;
    }
    let t = mla::<FMA>(x, HPINV, TOINT);
    let xn = t - TOINT;
    let t1 = mla::<FMA>(-xn, MP2, mla::<FMA>(-xn, MP1, x));
    let n = lo(t) & 1 != 0;
    if w <= G4 {
        // `da = xn * mp3` has two uses, both subtractions: fused into each.
        let a = mla::<FMA>(-xn, MP3, t1);
        let da = mla::<FMA>(-xn, MP3, t1 - a);
        return reduced::<FMA>(n, a, da);
    }
    if w <= G5 {
        let t = mla::<FMA>(-xn, PP3, t1);
        let da = mla::<FMA>(-xn, PP3, t1 - t);
        let a = mla::<FMA>(-xn, PP4, t);
        let da = mla::<FMA>(-xn, PP4, t - a) + da;
        let (a, da) = eadd(a, da);
        return reduced::<FMA>(n, a, da);
    }
    let (n, a, da) = branred(x);
    let (a, da) = eadd(a, da);
    reduced::<FMA>(n & 1 != 0, a, da)
}

// Rust guideline compliant 2026-05-18
