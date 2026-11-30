// SPDX-FileCopyrightText: 2001-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `atan` and `atan2` (`dbl-64/s_atan.c`, `e_atan2.c`, `atnat.h`,
//! `atnat2.h`, `uatan.tbl`): IBM's Accurate Mathematical Library in glibc,
//! with their FMA builds, where `dla.h`'s `EMULV` is an FMA and GCC fuses
//! the rest where it can ([`mla`]).

use crate::bits::{hi, lo, mla, words};
use crate::tables::UATAN_CIJ;

const D3: f64 = words(0xbfd5_5555_u32 as i32, 0x5555_5555);
const D5: f64 = words(0x3fc9_9999, 0x9999_97fd);
const D7: f64 = words(0xbfc2_4924_u32 as i32, 0x923f_7603);
const D9: f64 = words(0x3fbc_71c6, 0xe512_9a3b);
const D11: f64 = words(0xbfb7_4580_u32 as i32, 0x22b1_3c25);
const D13: f64 = words(0x3fb3_75f0, 0x8b31_cbce);
const A: f64 = words(0x3e4b_b67a, 0);
const B: f64 = words(0x3fb0_0000, 0);
const C: f64 = words(0x3ff0_0000, 0);
const D: f64 = words(0x4030_0000, 0);
const E: f64 = words(0x4334_9ff2, 0);
const HPI: f64 = words(0x3ff9_21fb, 0x5444_2d18);
const MHPI: f64 = words(0xbff9_21fb_u32 as i32, 0x5444_2d18);
const HPI1: f64 = words(0x3c91_a626, 0x3314_5c07);
const INV16: f64 = words(0x3fb0_0000, 0);
const OPI: f64 = words(0x4009_21fb, 0x5444_2d18);
const OPI1: f64 = words(0x3ca1_a626, 0x3314_5c07);
const MOPI: f64 = words(0xc009_21fb_u32 as i32, 0x5444_2d18);
const QPI: f64 = words(0x3fe9_21fb, 0x5444_2d18);
const MQPI: f64 = words(0xbfe9_21fb_u32 as i32, 0x5444_2d18);
const TQPI: f64 = words(0x4002_d97c, 0x7f33_21d2);
const MTQPI: f64 = words(0xc002_d97c_u32 as i32, 0x7f33_21d2);
const TWO500: f64 = words(0x5f30_0000, 0);
const TWOM500: f64 = words(0x20b0_0000, 0);
const TWO52: f64 = crate::hex::hf("0x1.0p52");
const CN: f64 = 134217729.0;

/// `cij[i][j]`.
fn cij(i: usize, j: usize) -> f64 {
    UATAN_CIJ[7 * i + j]
}

/// `EMULV`: `x * y` exactly, as a product and its error.
fn emulv<const FMA: bool>(x: f64, y: f64) -> (f64, f64) {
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
    let z = x * y;
    let zz = (((hx * hy - z) + hx * ty) + tx * hy) + tx * ty;
    (z, zz)
}

/// `ESUB`.
fn esub(x: f64, y: f64) -> (f64, f64) {
    let z = x - y;
    let zz = if x.abs() > y.abs() {
        (x - z) - y
    } else {
        x - (y + z)
    };
    (z, zz)
}

/// `EADD`.
fn eadd(x: f64, y: f64) -> (f64, f64) {
    let z = x + y;
    let zz = if x.abs() > y.abs() {
        (x - z) + y
    } else {
        (y - z) + x
    };
    (z, zz)
}

/// `d3 + v * (d5 + … + v * d13)`.
fn poly_d<const FMA: bool>(v: f64) -> f64 {
    let y = mla::<FMA>(v, D13, D11);
    let y = mla::<FMA>(v, y, D9);
    let y = mla::<FMA>(v, y, D7);
    let y = mla::<FMA>(v, y, D5);
    mla::<FMA>(v, y, D3)
}

/// `cij[i][2] + z * (cij[i][3] + … + z * cij[i][6])`.
fn poly_c<const FMA: bool>(i: usize, z: f64) -> f64 {
    let y = mla::<FMA>(z, cij(i, 6), cij(i, 5));
    let y = mla::<FMA>(z, y, cij(i, 4));
    let y = mla::<FMA>(z, y, cij(i, 3));
    mla::<FMA>(z, y, cij(i, 2))
}

/// `(int) ((TWO52 + 256 * u) - TWO52) - 16`.
fn index<const FMA: bool>(u: f64) -> usize {
    ((mla::<FMA>(256.0, u, TWO52) - TWO52) as i32 - 16) as usize
}

/// `__atan`.
pub fn atan<const FMA: bool>(x: f64) -> f64 {
    let ux = hi(x);
    let dx = lo(x);
    if ux & 0x7ff0_0000 == 0x7ff0_0000 && ((ux & 0x000f_ffff) as u32 | dx) != 0 {
        return x + x;
    }
    let u = if x < 0.0 { -x } else { x };
    if u < C {
        if u < B {
            if u < A {
                return x;
            }
            let v = x * x;
            return mla::<FMA>(poly_d::<FMA>(v), x * v, x);
        }
        let i = index::<FMA>(u);
        let z = u - cij(i, 0);
        let yy = poly_c::<FMA>(i, z);
        let y = mla::<FMA>(yy, z, cij(i, 1));
        return y.copysign(x);
    }
    if u < D {
        let w = 1.0 / u;
        let (t1, t2) = emulv::<FMA>(w, u);
        // `ww = w * (…)` has one use, the sum below: fused into it.
        let i = index::<FMA>(w);
        let z = mla::<FMA>(w, (1.0 - t1) - t2, w - cij(i, 0));
        let yy = mla::<FMA>(-z, poly_c::<FMA>(i, z), HPI1);
        let t1 = HPI - cij(i, 1);
        return (t1 + yy).copysign(x);
    }
    if u < E {
        let w = 1.0 / u;
        let v = w * w;
        let (t1, t2) = emulv::<FMA>(w, u);
        let p = poly_d::<FMA>(v);
        let (t3, cor) = esub(HPI, w);
        // Both products, `yy * (w * v)` and `ww`, feed the subtractions.
        let yy = mla::<FMA>(-p, w * v, mla::<FMA>(-w, (1.0 - t1) - t2, HPI1 + cor));
        return (t3 + yy).copysign(x);
    }
    if x > 0.0 { HPI } else { MHPI }
}

/// `__ieee754_atan2`.
pub fn atan2<const FMA: bool>(y: f64, x: f64) -> f64 {
    const EP: i32 = 59_768_832;
    const EM: i32 = -59_768_832;
    let ux = hi(x);
    let dx = lo(x);
    if ux & 0x7ff0_0000 == 0x7ff0_0000 && ((ux & 0x000f_ffff) as u32 | dx) != 0 {
        return x + y;
    }
    let uy = hi(y);
    let dy = lo(y);
    if uy & 0x7ff0_0000 == 0x7ff0_0000 && ((uy & 0x000f_ffff) as u32 | dy) != 0 {
        return y + y;
    }
    if uy == 0 {
        if dy == 0 {
            return if ux as u32 & 0x8000_0000 == 0 {
                0.0
            } else {
                OPI
            };
        }
    } else if uy as u32 == 0x8000_0000 && dy == 0 {
        return if ux as u32 & 0x8000_0000 == 0 {
            -0.0
        } else {
            MOPI
        };
    }
    if x == 0.0 {
        return if uy as u32 & 0x8000_0000 == 0 {
            HPI
        } else {
            MHPI
        };
    }
    if ux == 0x7ff0_0000 {
        if dx == 0 {
            if uy == 0x7ff0_0000 {
                if dy == 0 {
                    return QPI;
                }
            } else if uy as u32 == 0xfff0_0000 {
                if dy == 0 {
                    return MQPI;
                }
            } else {
                return if uy as u32 & 0x8000_0000 == 0 {
                    0.0
                } else {
                    -0.0
                };
            }
        }
    } else if ux as u32 == 0xfff0_0000 && dx == 0 {
        if uy == 0x7ff0_0000 {
            if dy == 0 {
                return TQPI;
            }
        } else if uy as u32 == 0xfff0_0000 {
            if dy == 0 {
                return MTQPI;
            }
        } else {
            return if uy as u32 & 0x8000_0000 == 0 {
                OPI
            } else {
                MOPI
            };
        }
    }
    if uy == 0x7ff0_0000 {
        if dy == 0 {
            return HPI;
        }
    } else if uy as u32 == 0xfff0_0000 && dy == 0 {
        return MHPI;
    }
    let mut ax = if x < 0.0 { -x } else { x };
    let mut ay = if y < 0.0 { -y } else { y };
    let de = (uy & 0x7ff0_0000) - (ux & 0x7ff0_0000);
    if de >= EP {
        return if y > 0.0 { HPI } else { MHPI };
    }
    if de <= EM {
        if x > 0.0 {
            return (ay / ax).copysign(y);
        }
        return if y > 0.0 { OPI } else { MOPI };
    }
    if ax < TWOM500 || ay < TWOM500 {
        ax *= TWO500;
        ay *= TWO500;
    }
    if ax > TWO500 || ay > TWO500 {
        ax *= TWOM500;
        ay *= TWOM500;
    }
    let (u, du);
    if ay < ax {
        u = ay / ax;
        let (v, vv) = emulv::<FMA>(ax, u);
        du = ((ay - v) - vv) / ax;
    } else {
        u = ax / ay;
        let (v, vv) = emulv::<FMA>(ay, u);
        du = ((ax - v) - vv) / ay;
    }
    let z = if x > 0.0 {
        if ay < ax {
            if u < INV16 {
                let v = u * u;
                let zz = mla::<FMA>(u * v, poly_d::<FMA>(v), du);
                u + zz
            } else {
                let i = index::<FMA>(u);
                let t3 = u - cij(i, 0);
                let (v, dv) = eadd(t3, du);
                let t1 = cij(i, 1);
                let t2 = cij(i, 2);
                let q = mla::<FMA>(
                    v,
                    mla::<FMA>(v, mla::<FMA>(v, cij(i, 6), cij(i, 5)), cij(i, 4)),
                    cij(i, 3),
                );
                // `dv * t2 + v * v * (…)`: the first product is the one fused.
                let inner = if FMA {
                    dv.mul_add(t2, v * v * q)
                } else {
                    dv * t2 + v * v * q
                };
                let zz = mla::<FMA>(v, t2, inner);
                t1 + zz
            }
        } else if u < INV16 {
            let v = u * u;
            let (t2, cor) = esub(HPI, u);
            let t3 = mla::<FMA>(-(u * v), poly_d::<FMA>(v), (HPI1 + cor) - du);
            t2 + t3
        } else {
            let i = index::<FMA>(u);
            let v = (u - cij(i, 0)) + du;
            let zz = mla::<FMA>(-v, poly_c::<FMA>(i, v), HPI1);
            let t1 = HPI - cij(i, 1);
            t1 + zz
        }
    } else if ax < ay {
        if u < INV16 {
            let v = u * u;
            let (t2, cor) = eadd(HPI, u);
            let t3 = mla::<FMA>(u * v, poly_d::<FMA>(v), (HPI1 + cor) + du);
            t2 + t3
        } else {
            let i = index::<FMA>(u);
            let v = (u - cij(i, 0)) + du;
            let zz = mla::<FMA>(v, poly_c::<FMA>(i, v), HPI1);
            let t1 = HPI + cij(i, 1);
            t1 + zz
        }
    } else if u < INV16 {
        let v = u * u;
        let (t2, cor) = esub(OPI, u);
        let t3 = mla::<FMA>(-(u * v), poly_d::<FMA>(v), (OPI1 + cor) - du);
        t2 + t3
    } else {
        let i = index::<FMA>(u);
        let v = (u - cij(i, 0)) + du;
        let zz = mla::<FMA>(-v, poly_c::<FMA>(i, v), OPI1);
        let t1 = OPI - cij(i, 1);
        t1 + zz
    };
    z.copysign(y)
}

// Rust guideline compliant 2026-05-18
