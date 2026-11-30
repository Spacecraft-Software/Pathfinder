// SPDX-FileCopyrightText: 1993 Sun Microsystems, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: SunPro AND LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! The Bessel functions `j0`, `j1`, `jn`, `y0`, `y1` and `yn` (fdlibm's,
//! in `dbl-64/e_j0.c`, `e_j1.c`, `e_jn.c`, as glibc keeps them). One build
//! each; the `sincos`, `cos` and `log` they call are the dispatched ones.
//!
//! Developed at SunPro, a Sun Microsystems, Inc. business. Permission to
//! use, copy, modify, and distribute this software is freely granted,
//! provided that this notice is preserved.

use crate::bits::{hi, lo};
use crate::tables::{
    J0_INVSQRTPI, J0_PR2, J0_PR3, J0_PR5, J0_PR8, J0_PS2, J0_PS3, J0_PS5, J0_PS8, J0_QR2, J0_QR3,
    J0_QR5, J0_QR8, J0_QS2, J0_QS3, J0_QS5, J0_QS8, J0_R, J0_S, J0_TPI, J0_U, J0_V, J1_PR2, J1_PR3,
    J1_PR5, J1_PR8, J1_PS2, J1_PS3, J1_PS5, J1_PS8, J1_QR2, J1_QR3, J1_QR5, J1_QR8, J1_QS2, J1_QS3,
    J1_QS5, J1_QS8, J1_R, J1_S, J1_U0, J1_V0,
};
use crate::{cos, log, sincos};

const INVSQRTPI: f64 = J0_INVSQRTPI;
const TPI: f64 = J0_TPI;

/// Which of the four tables a large `x` takes (`pzero`, `qzero`, …).
fn band(ix: i32) -> usize {
    if ix >= 0x4020_0000 {
        0
    } else if ix >= 0x4012_2e8b {
        1
    } else if ix >= 0x4006_db6d {
        2
    } else {
        3
    }
}

/// `pzero` and `pone`: `1 + r / s` over the band's tables.
fn p_asym(x: f64, pr: [&[f64; 6]; 4], ps: [&[f64; 5]; 4]) -> f64 {
    let ix = hi(x) & 0x7fff_ffff;
    if ix >= 0x41b0_0000 {
        return 1.0;
    }
    let b = band(ix);
    let (p, q) = (pr[b], ps[b]);
    let z = 1.0 / (x * x);
    let r1 = p[0] + z * p[1];
    let z2 = z * z;
    let r2 = p[2] + z * p[3];
    let z4 = z2 * z2;
    let r3 = p[4] + z * p[5];
    let r = r1 + z2 * r2 + z4 * r3;
    let s1 = 1.0 + z * q[0];
    let s2 = q[1] + z * q[2];
    let s3 = q[3] + z * q[4];
    let s = s1 + z2 * s2 + z4 * s3;
    1.0 + r / s
}

/// `qzero` and `qone`: `(c + r / s) / x` over the band's tables.
fn q_asym(x: f64, c: f64, qr: [&[f64; 6]; 4], qs: [&[f64; 6]; 4]) -> f64 {
    let ix = hi(x) & 0x7fff_ffff;
    if ix >= 0x41b0_0000 {
        return c / x;
    }
    let b = band(ix);
    let (p, q) = (qr[b], qs[b]);
    let z = 1.0 / (x * x);
    let r1 = p[0] + z * p[1];
    let z2 = z * z;
    let r2 = p[2] + z * p[3];
    let z4 = z2 * z2;
    let r3 = p[4] + z * p[5];
    let z6 = z4 * z2;
    let r = r1 + z2 * r2 + z4 * r3;
    let s1 = 1.0 + z * q[0];
    let s2 = q[1] + z * q[2];
    let s3 = q[3] + z * q[4];
    let s = s1 + z2 * s2 + z4 * s3 + z6 * q[5];
    (c + r / s) / x
}

fn pzero(x: f64) -> f64 {
    p_asym(
        x,
        [&J0_PR8, &J0_PR5, &J0_PR3, &J0_PR2],
        [&J0_PS8, &J0_PS5, &J0_PS3, &J0_PS2],
    )
}

fn qzero(x: f64) -> f64 {
    q_asym(
        x,
        -0.125,
        [&J0_QR8, &J0_QR5, &J0_QR3, &J0_QR2],
        [&J0_QS8, &J0_QS5, &J0_QS3, &J0_QS2],
    )
}

fn pone(x: f64) -> f64 {
    p_asym(
        x,
        [&J1_PR8, &J1_PR5, &J1_PR3, &J1_PR2],
        [&J1_PS8, &J1_PS5, &J1_PS3, &J1_PS2],
    )
}

fn qone(x: f64) -> f64 {
    q_asym(
        x,
        0.375,
        [&J1_QR8, &J1_QR5, &J1_QR3, &J1_QR2],
        [&J1_QS8, &J1_QS5, &J1_QS3, &J1_QS2],
    )
}

/// `__ieee754_j0`.
pub fn j0(x: f64) -> f64 {
    let ix = hi(x) & 0x7fff_ffff;
    if ix >= 0x7ff0_0000 {
        return 1.0 / (x * x);
    }
    let x = x.abs();
    if ix >= 0x4000_0000 {
        let (s, c) = sincos(x);
        let mut ss = s - c;
        let mut cc = s + c;
        if ix < 0x7fe0_0000 {
            let z = -cos(x + x);
            if s * c < 0.0 {
                cc = z / ss;
            } else {
                ss = z / cc;
            }
        }
        if ix > 0x4800_0000 {
            return (INVSQRTPI * cc) / x.sqrt();
        }
        let u = pzero(x);
        let v = qzero(x);
        return INVSQRTPI * (u * cc - v * ss) / x.sqrt();
    }
    if ix < 0x3f20_0000 {
        if ix < 0x3e40_0000 {
            return 1.0;
        }
        return 1.0 - 0.25 * x * x;
    }
    let (r, s) = (J0_R, J0_S);
    let z = x * x;
    let r1 = z * r[2];
    let z2 = z * z;
    let r2 = r[3] + z * r[4];
    let z4 = z2 * z2;
    let rr = r1 + z2 * r2 + z4 * r[5];
    let s1 = 1.0 + z * s[1];
    let s2 = s[2] + z * s[3];
    let ss = s1 + z2 * s2 + z4 * s[4];
    if ix < 0x3ff0_0000 {
        return 1.0 + z * (-0.25 + (rr / ss));
    }
    let u = 0.5 * x;
    (1.0 + u) * (1.0 - u) + z * (rr / ss)
}

/// `__ieee754_y0`.
pub fn y0(x: f64) -> f64 {
    let hx = hi(x);
    let lx = lo(x);
    let ix = 0x7fff_ffff & hx;
    if ix >= 0x7ff0_0000 {
        return 1.0 / (x + x * x);
    }
    if ix as u32 | lx == 0 {
        return -1.0 / 0.0;
    }
    if hx < 0 {
        return 0.0 / (0.0 * x);
    }
    if ix >= 0x4000_0000 {
        let (s, c) = sincos(x);
        let mut ss = s - c;
        let mut cc = s + c;
        if ix < 0x7fe0_0000 {
            let z = -cos(x + x);
            if s * c < 0.0 {
                cc = z / ss;
            } else {
                ss = z / cc;
            }
        }
        if ix > 0x4800_0000 {
            return (INVSQRTPI * ss) / x.sqrt();
        }
        let u = pzero(x);
        let v = qzero(x);
        return INVSQRTPI * (u * ss + v * cc) / x.sqrt();
    }
    if ix <= 0x3e40_0000 {
        return J0_U[0] + TPI * log(x);
    }
    let (uu, vv) = (J0_U, J0_V);
    let z = x * x;
    let u1 = uu[0] + z * uu[1];
    let z2 = z * z;
    let u2 = uu[2] + z * uu[3];
    let z4 = z2 * z2;
    let u3 = uu[4] + z * uu[5];
    let z6 = z4 * z2;
    let u = u1 + z2 * u2 + z4 * u3 + z6 * uu[6];
    let v1 = 1.0 + z * vv[0];
    let v2 = vv[1] + z * vv[2];
    let v = v1 + z2 * v2 + z4 * vv[3];
    u / v + TPI * (j0(x) * log(x))
}

/// `__ieee754_j1`.
pub fn j1(x: f64) -> f64 {
    let hx = hi(x);
    let ix = hx & 0x7fff_ffff;
    if ix >= 0x7ff0_0000 {
        return 1.0 / x;
    }
    let y = x.abs();
    if ix >= 0x4000_0000 {
        let (s, c) = sincos(y);
        let mut ss = -s - c;
        let mut cc = s - c;
        if ix < 0x7fe0_0000 {
            let z = cos(y + y);
            if s * c > 0.0 {
                cc = z / ss;
            } else {
                ss = z / cc;
            }
        }
        let z = if ix > 0x4800_0000 {
            (INVSQRTPI * cc) / y.sqrt()
        } else {
            let u = pone(y);
            let v = qone(y);
            INVSQRTPI * (u * cc - v * ss) / y.sqrt()
        };
        return if hx < 0 { -z } else { z };
    }
    if ix < 0x3e40_0000 && 1e300 + x > 1.0 {
        return 0.5 * x;
    }
    let (r, s) = (J1_R, J1_S);
    let z = x * x;
    let r1 = z * r[0];
    let z2 = z * z;
    let r2 = r[1] + z * r[2];
    let z4 = z2 * z2;
    let mut rr = r1 + z2 * r2 + z4 * r[3];
    rr *= x;
    let s1 = 1.0 + z * s[1];
    let s2 = s[2] + z * s[3];
    let s3 = s[4] + z * s[5];
    let ss = s1 + z2 * s2 + z4 * s3;
    x * 0.5 + rr / ss
}

/// `__ieee754_y1`.
pub fn y1(x: f64) -> f64 {
    let hx = hi(x);
    let lx = lo(x);
    let ix = 0x7fff_ffff & hx;
    if ix >= 0x7ff0_0000 {
        return 1.0 / (x + x * x);
    }
    if ix as u32 | lx == 0 {
        return -1.0 / 0.0;
    }
    if hx < 0 {
        return 0.0 / (0.0 * x);
    }
    if ix >= 0x4000_0000 {
        let (s, c) = sincos(x);
        let mut ss = -s - c;
        let mut cc = s - c;
        if ix < 0x7fe0_0000 {
            let z = cos(x + x);
            if s * c > 0.0 {
                cc = z / ss;
            } else {
                ss = z / cc;
            }
        }
        if ix > 0x4800_0000 {
            return (INVSQRTPI * ss) / x.sqrt();
        }
        let u = pone(x);
        let v = qone(x);
        return INVSQRTPI * (u * ss + v * cc) / x.sqrt();
    }
    if ix <= 0x3c90_0000 {
        return -TPI / x;
    }
    let (uu, vv) = (J1_U0, J1_V0);
    let z = x * x;
    let u1 = uu[0] + z * uu[1];
    let z2 = z * z;
    let u2 = uu[2] + z * uu[3];
    let z4 = z2 * z2;
    let u = u1 + z2 * u2 + z4 * uu[4];
    let v1 = 1.0 + z * vv[0];
    let v2 = vv[1] + z * vv[2];
    let v3 = vv[3] + z * vv[4];
    let v = v1 + z2 * v2 + z4 * v3;
    x * (u / v) + TPI * (j1(x) * log(x) - 1.0 / x)
}

/// Whether `x` is a NaN, as `e_jn.c` tests it.
fn jn_nan(x: f64) -> bool {
    let ix = hi(x) & 0x7fff_ffff;
    let lx = lo(x) as i32;
    (ix as u32 | ((lx | lx.wrapping_neg()) as u32 >> 31)) > 0x7ff0_0000
}

/// `__ieee754_jn`.
pub fn jn(n: i32, x: f64) -> f64 {
    let mut hx = hi(x);
    let ix = 0x7fff_ffff & hx;
    let lx = lo(x);
    if jn_nan(x) {
        return x + x;
    }
    let (mut n, mut x) = (n, x);
    if n < 0 {
        n = n.wrapping_neg();
        x = -x;
        hx ^= 0x8000_0000_u32 as i32;
    }
    if n == 0 {
        return j0(x);
    }
    if n == 1 {
        return j1(x);
    }
    let sgn = (n & 1) & (hx >> 31);
    let x = x.abs();
    let b;
    if ix as u32 | lx == 0 || ix >= 0x7ff0_0000 {
        return if sgn == 1 { -0.0 } else { 0.0 };
    } else if f64::from(n) <= x {
        if ix >= 0x52d0_0000 {
            let (s, c) = sincos(x);
            let temp = match n & 3 {
                0 => c + s,
                1 => -c + s,
                2 => -c - s,
                _ => c - s,
            };
            b = INVSQRTPI * temp / x.sqrt();
        } else {
            let mut a = j0(x);
            let mut bb = j1(x);
            for i in 1..n {
                let temp = bb;
                bb = bb * (f64::from(i + i) / x) - a;
                a = temp;
            }
            b = bb;
        }
    } else if ix < 0x3e10_0000 {
        if n > 33 {
            b = 0.0;
        } else {
            let temp = x * 0.5;
            let mut bb = temp;
            let mut a = 1.0;
            for i in 2..=n {
                a *= f64::from(i);
                bb *= temp;
            }
            b = bb / a;
        }
    } else {
        let w = f64::from(n + n) / x;
        let h = 2.0 / x;
        let mut q0 = w;
        let mut z = w + h;
        let mut q1 = w * z - 1.0;
        let mut k = 1;
        while q1 < 1.0e9 {
            k += 1;
            z += h;
            let tmp = z * q1 - q0;
            q0 = q1;
            q1 = tmp;
        }
        let m = n + n;
        let mut t = 0.0;
        let mut i = 2 * (n + k);
        while i >= m {
            t = 1.0 / (f64::from(i) / x - t);
            i -= 2;
        }
        let mut a = t;
        let mut bb = 1.0;
        let mut tmp = f64::from(n);
        let v = 2.0 / x;
        tmp *= log((v * tmp).abs());
        let mut di = f64::from(2 * (n - 1));
        if tmp < 7.09782712893383973096e+02 {
            for _ in (1..n).rev() {
                let temp = bb;
                bb *= di;
                bb = bb / x - a;
                a = temp;
                di -= 2.0;
            }
        } else {
            for _ in (1..n).rev() {
                let temp = bb;
                bb *= di;
                bb = bb / x - a;
                a = temp;
                di -= 2.0;
                if bb > 1e100 {
                    a /= bb;
                    t /= bb;
                    bb = 1.0;
                }
            }
        }
        let z = j0(x);
        let w = j1(x);
        b = if z.abs() >= w.abs() {
            t * z / bb
        } else {
            t * w / a
        };
    }
    let ret = if sgn == 1 { -b } else { b };
    if ret == 0.0 {
        return f64::MIN_POSITIVE.copysign(ret) * f64::MIN_POSITIVE;
    }
    ret
}

/// `__ieee754_yn`.
pub fn yn(n: i32, x: f64) -> f64 {
    let hx = hi(x);
    let ix = 0x7fff_ffff & hx;
    let lx = lo(x);
    if jn_nan(x) {
        return x + x;
    }
    let mut sign = 1;
    let mut n = n;
    if n < 0 {
        n = n.wrapping_neg();
        sign = 1 - ((n & 1) << 1);
    }
    if n == 0 {
        return y0(x);
    }
    if ix as u32 | lx == 0 {
        return f64::from(-sign) / 0.0;
    }
    if hx < 0 {
        return 0.0 / (0.0 * x);
    }
    let ret;
    if n == 1 {
        ret = f64::from(sign) * y1(x);
    } else {
        if ix == 0x7ff0_0000 {
            return 0.0;
        }
        let b;
        if ix >= 0x52d0_0000 {
            let (s, c) = sincos(x);
            let temp = match n & 3 {
                0 => s - c,
                1 => -s - c,
                2 => -s + c,
                _ => s + c,
            };
            b = INVSQRTPI * temp / x.sqrt();
        } else {
            let mut a = y0(x);
            let mut bb = y1(x);
            let mut high = hi(bb) as u32;
            let mut i = 1;
            while i < n && high != 0xfff0_0000 {
                let temp = bb;
                bb = (f64::from(i + i) / x) * bb - a;
                high = hi(bb) as u32;
                a = temp;
                i += 1;
            }
            b = bb;
        }
        ret = if sign > 0 { b } else { -b };
    }
    if ret.is_infinite() {
        return f64::MAX.copysign(ret) * f64::MAX;
    }
    ret
}

// Rust guideline compliant 2026-05-18
