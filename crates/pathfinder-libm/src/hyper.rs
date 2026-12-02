// SPDX-FileCopyrightText: 1993 Sun Microsystems, Inc.
// SPDX-FileCopyrightText: 1997-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: SunPro AND LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! `log10`, the hyperbolic functions and their inverses (fdlibm's, in
//! `dbl-64/e_log10.c`, `e_cosh.c`, `e_sinh.c`, `s_tanh.c`, `e_acosh.c`,
//! `s_asinh.c`, `e_atanh.c`), glibc's `cbrt` (`s_cbrt.c`) and `hypot`
//! (`e_hypot.c`). glibc builds them once; the `exp`, `log`, `expm1` and
//! `log1p` they call are the dispatched ones, as glibc's ifunc'd internal
//! symbols are.
//!
//! Developed at SunPro, a Sun Microsystems, Inc. business. Permission to
//! use, copy, modify, and distribute this software is freely granted,
//! provided that this notice is preserved.

use crate::bits::{hi, i64_of, lo, of_i64};
use crate::exact::{frexp, ldexp};
use crate::hex::hf;
use crate::{exp, expm1, log, log1p};

/// `__ieee754_log10`.
pub fn log10(mut x: f64) -> f64 {
    const TWO54: f64 = 1.80143985094819840000e+16;
    const IVLN10: f64 = 4.34294481903251816668e-01;
    const LOG10_2HI: f64 = 3.01029995663611771306e-01;
    const LOG10_2LO: f64 = 3.69423907715893078616e-13;
    let mut hx = i64_of(x);
    let mut k: i32 = 0;
    if hx < 0x0010_0000_0000_0000 {
        if hx & 0x7fff_ffff_ffff_ffff == 0 {
            return -TWO54 / x.abs();
        }
        if hx < 0 {
            return (x - x) / (x - x);
        }
        k -= 54;
        x *= TWO54;
        hx = i64_of(x);
    }
    if hx >= 0x7ff0_0000_0000_0000 {
        return x + x;
    }
    k += ((hx >> 52) - 1023) as i32;
    // `((uint64_t) k & 0x8000000000000000) >> 63`: the conversion
    // sign-extends, so this is whether `k` is negative.
    let i = i64::from(k < 0);
    hx = (hx & 0x000f_ffff_ffff_ffff) | ((0x3ff - i) << 52);
    let y = f64::from(k + i as i32);
    x = of_i64(hx);
    let z = y * LOG10_2LO + IVLN10 * log(x);
    z + y * LOG10_2HI
}

/// `__ieee754_cosh`.
pub fn cosh(x: f64) -> f64 {
    let ix = hi(x) & 0x7fff_ffff;
    if ix < 0x4036_0000 {
        if ix < 0x3fd6_2e43 {
            if ix < 0x3c80_0000 {
                return 1.0;
            }
            let t = expm1(x.abs());
            let w = 1.0 + t;
            return 1.0 + (t * t) / (w + w);
        }
        let t = exp(x.abs());
        return 0.5 * t + 0.5 / t;
    }
    if ix < 0x4086_2e42 {
        return 0.5 * exp(x.abs());
    }
    let fix = i64_of(x) & 0x7fff_ffff_ffff_ffff;
    if fix <= 0x4086_33ce_8fb9_f87d {
        let w = exp(0.5 * x.abs());
        let t = 0.5 * w;
        return t * w;
    }
    if ix >= 0x7ff0_0000 {
        return x * x;
    }
    1.0e300 * 1.0e300
}

/// `__ieee754_sinh`.
pub fn sinh(x: f64) -> f64 {
    const SHUGE: f64 = 1.0e307;
    let jx = hi(x);
    let ix = jx & 0x7fff_ffff;
    if ix >= 0x7ff0_0000 {
        return x + x;
    }
    let h = if jx < 0 { -0.5 } else { 0.5 };
    if ix < 0x4036_0000 {
        if ix < 0x3e30_0000 && SHUGE + x > 1.0 {
            return x;
        }
        let t = expm1(x.abs());
        if ix < 0x3ff0_0000 {
            return h * (2.0 * t - t * t / (t + 1.0));
        }
        return h * (t + t / (t + 1.0));
    }
    if ix < 0x4086_2e42 {
        return h * exp(x.abs());
    }
    let lx = lo(x);
    if ix < 0x4086_33ce || (ix == 0x4086_33ce && lx <= 0x8fb9_f87d) {
        let w = exp(0.5 * x.abs());
        let t = h * w;
        return t * w;
    }
    x * SHUGE
}

/// `__tanh`.
pub fn tanh(x: f64) -> f64 {
    let jx = hi(x);
    let lx = lo(x);
    let ix = jx & 0x7fff_ffff;
    if ix >= 0x7ff0_0000 {
        return if jx >= 0 {
            1.0 / x + 1.0
        } else {
            1.0 / x - 1.0
        };
    }
    let z;
    if ix < 0x4036_0000 {
        if ix as u32 | lx == 0 {
            return x;
        }
        if ix < 0x3c80_0000 {
            return x * (1.0 + x);
        }
        if ix >= 0x3ff0_0000 {
            let t = expm1(2.0 * x.abs());
            z = 1.0 - 2.0 / (t + 2.0);
        } else {
            let t = expm1(-2.0 * x.abs());
            z = -t / (t + 2.0);
        }
    } else {
        z = 1.0 - 1.0e-300;
    }
    if jx >= 0 { z } else { -z }
}

const LN2: f64 = 6.93147180559945286227e-01;

/// `__ieee754_acosh`.
pub fn acosh(x: f64) -> f64 {
    let hx = i64_of(x);
    if hx > 0x4000_0000_0000_0000 {
        if hx >= 0x41b0_0000_0000_0000 {
            if hx >= 0x7ff0_0000_0000_0000 {
                return x + x;
            }
            return log(x) + LN2;
        }
        let t = x * x;
        return log(2.0 * x - 1.0 / (x + (t - 1.0).sqrt()));
    }
    if hx > 0x3ff0_0000_0000_0000 {
        let t = x - 1.0;
        return log1p(t + (2.0 * t + t * t).sqrt());
    }
    if hx == 0x3ff0_0000_0000_0000 {
        return 0.0;
    }
    (x - x) / (x - x)
}

/// `__asinh`.
pub fn asinh(x: f64) -> f64 {
    let ix = hi(x) & 0x7fff_ffff;
    if ix < 0x3e30_0000 && 1.0e300 + x > 1.0 {
        return x;
    }
    let w;
    if ix > 0x41b0_0000 {
        if ix >= 0x7ff0_0000 {
            return x + x;
        }
        w = log(x.abs()) + LN2;
    } else {
        let xa = x.abs();
        if ix > 0x4000_0000 {
            w = log(2.0 * xa + 1.0 / ((xa * xa + 1.0).sqrt() + xa));
        } else {
            let t = xa * xa;
            w = log1p(xa + t / (1.0 + (1.0 + t).sqrt()));
        }
    }
    w.copysign(x)
}

/// `__ieee754_atanh`.
pub fn atanh(x: f64) -> f64 {
    let xa = x.abs();
    let t;
    if xa < 0.5 {
        if xa < hf("0x1.0p-28") {
            return x;
        }
        let t2 = xa + xa;
        t = 0.5 * log1p(t2 + t2 * xa / (1.0 - xa));
    } else if xa < 1.0 {
        t = 0.5 * log1p((xa + xa) / (1.0 - xa));
    } else {
        if xa > 1.0 {
            return (x - x) / (x - x);
        }
        // `xa` is 1 here, or NaN.
        return x / 0.0;
    }
    t.copysign(x)
}

/// `__cbrt`.
pub fn cbrt(x: f64) -> f64 {
    const CBRT2: f64 = 1.2599210498948731648;
    const SQR_CBRT2: f64 = 1.5874010519681994748;
    const FACTOR: [f64; 5] = [1.0 / SQR_CBRT2, 1.0 / CBRT2, 1.0, CBRT2, SQR_CBRT2];
    let (xm, xe) = frexp(x.abs());
    if xe == 0 && (x.is_nan() || x.is_infinite() || x == 0.0) {
        return x + x;
    }
    // glibc's nesting, as Horner's rule in the same order.
    let a = 0.784932344976639262 - 0.145263899385486377 * xm;
    let u = 0.354895765043919860
        + (1.50819193781584896
            + (-2.11499494167371287
                + (2.44693122563534430 + (-1.83469277483613086 + a * xm) * xm) * xm)
                * xm)
            * xm;
    let t2 = u * u * u;
    let ym = u * (t2 + 2.0 * xm) / (2.0 * t2 + xm) * FACTOR[(2 + xe % 3) as usize];
    ldexp(if x > 0.0 { ym } else { -ym }, xe / 3)
}

/// `kernel` of `e_hypot.c`, without FMA: `hypot` has one build.
fn hypot_kernel(ax: f64, ay: f64) -> f64 {
    let mut h = (ax * ax + ay * ay).sqrt();
    let (t1, t2);
    if h <= 2.0 * ay {
        let delta = h - ay;
        t1 = ax * (2.0 * delta - ax);
        t2 = (delta - 2.0 * (ax - ay)) * delta;
    } else {
        let delta = h - ax;
        t1 = 2.0 * delta * (ax - 2.0 * ay);
        t2 = (4.0 * delta - ay) * ay + delta * delta;
    }
    h -= (t1 + t2) / (2.0 * h);
    h
}

/// `__hypot`.
pub fn hypot(x: f64, y: f64) -> f64 {
    const SCALE: f64 = hf("0x1p-600");
    const LARGE_VAL: f64 = hf("0x1p+511");
    const TINY_VAL: f64 = hf("0x1p-459");
    const EPS: f64 = hf("0x1p-54");
    if !x.is_finite() || !y.is_finite() {
        if x.is_infinite() || y.is_infinite() {
            return f64::INFINITY;
        }
        return x + y;
    }
    let x = x.abs();
    let y = y.abs();
    let ax = if x < y { y } else { x };
    let ay = if x < y { x } else { y };
    if ax > LARGE_VAL {
        if ay <= ax * EPS {
            return ax + ay;
        }
        return hypot_kernel(ax * SCALE, ay * SCALE) / SCALE;
    }
    if ay < TINY_VAL {
        if ax >= ay / EPS {
            return ax + ay;
        }
        return hypot_kernel(ax / SCALE, ay / SCALE) * SCALE;
    }
    if ay <= ax * EPS {
        return ax + ay;
    }
    hypot_kernel(ax, ay)
}

// Rust guideline compliant 2026-05-18
