// SPDX-FileCopyrightText: 1993 Sun Microsystems, Inc.
// SPDX-FileCopyrightText: 1997-2024 Free Software Foundation, Inc.
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: SunPro AND LGPL-2.1-or-later AND (GPL-3.0-or-later OR MIT)

//! The functions whose answer is exact: glibc's code for them, where the
//! special cases (the sign of a zero, which NaN, which operand) are its
//! own.
//!
//! Developed at SunPro, a Sun Microsystems, Inc. business. Permission to
//! use, copy, modify, and distribute this software is freely granted,
//! provided that this notice is preserved. (`s_scalbn.c`, `s_modf.c`,
//! `s_nextafter.c`.)

use crate::bits::{hi, i64_of, lo, of_i64, words};

const TWO54: f64 = 1.80143985094819840000e+16;
const TWOM54: f64 = 5.55111512312578270212e-17;
const HUGE: f64 = 1.0e+300;
const TINY: f64 = 1.0e-300;

/// `scalbln` (`dbl-64/s_scalbln.c`); `scalbn` is the same code with an
/// `int`.
pub fn scalbln(mut x: f64, n: i64) -> f64 {
    let mut ix = i64_of(x);
    let mut k = (ix >> 52) & 0x7ff;
    if k == 0 {
        if ix & 0xf_ffff_ffff_ffff == 0 {
            return x;
        }
        x *= TWO54;
        ix = i64_of(x);
        k = ((ix >> 52) & 0x7ff) - 54;
    }
    if k == 0x7ff {
        return x + x;
    }
    if n < -50000 {
        return TINY * TINY.copysign(x);
    }
    if n > 50000 || k + n > 0x7fe {
        return HUGE * HUGE.copysign(x);
    }
    k += n;
    if k > 0 {
        return of_i64((ix & 0x800f_ffff_ffff_ffff_u64 as i64) | (k << 52));
    }
    if k <= -54 {
        return TINY * TINY.copysign(x);
    }
    k += 54;
    of_i64((ix & 0x800f_ffff_ffff_ffff_u64 as i64) | (k << 52)) * TWOM54
}

/// `scalbn`.
pub fn scalbn(x: f64, n: i32) -> f64 {
    scalbln(x, i64::from(n))
}

/// `ldexp` (`math/s_ldexp_template.c`).
pub fn ldexp(x: f64, n: i32) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x + x;
    }
    scalbn(x, n)
}

/// `frexp` (`dbl-64/s_frexp.c`).
pub fn frexp(mut x: f64) -> (f64, i32) {
    let mut ix = i64_of(x);
    let mut ex = (0x7ff & (ix >> 52)) as i32;
    let mut e = 0;
    if ex != 0x7ff && x != 0.0 {
        e = ex - 1022;
        if ex == 0 {
            x *= crate::hex::hf("0x1p54");
            ix = i64_of(x);
            ex = (0x7ff & (ix >> 52)) as i32;
            e = ex - 1022 - 54;
        }
        ix = (ix & 0x800f_ffff_ffff_ffff_u64 as i64) | 0x3fe0_0000_0000_0000;
        x = of_i64(ix);
    } else {
        x += x;
    }
    (x, e)
}

/// `modf` (`dbl-64/s_modf.c`): the fraction, then the integral part.
pub fn modf(x: f64) -> (f64, f64) {
    let i0 = i64_of(x);
    let j0 = (((i0 >> 52) & 0x7ff) - 0x3ff) as i32;
    if j0 < 52 {
        if j0 < 0 {
            return (x, of_i64(i0 & i64::MIN));
        }
        let i = 0x000f_ffff_ffff_ffff_u64 >> j0;
        if i0 as u64 & i == 0 {
            return (of_i64(i0 & i64::MIN), x);
        }
        let ip = of_i64(i0 & !(i as i64));
        return (x - ip, ip);
    }
    let ip = x * 1.0;
    if j0 == 0x400 && i0 & 0xf_ffff_ffff_ffff != 0 {
        return (x * 1.0, ip);
    }
    (of_i64(i0 & i64::MIN), ip)
}

/// `FP_ILOGB0` and `FP_ILOGBNAN` on x86-64.
const FP_ILOGB0: i32 = i32::MIN;
const FP_ILOGBNAN: i32 = i32::MIN;

/// `ilogb` (`dbl-64/e_ilogb.c`).
pub fn ilogb(x: f64) -> i32 {
    let mut hx = hi(x) & 0x7fff_ffff;
    if hx < 0x0010_0000 {
        let mut lx = lo(x) as i32;
        if hx | lx == 0 {
            return FP_ILOGB0;
        }
        let mut ix;
        if hx == 0 {
            ix = -1043;
            while lx > 0 {
                ix -= 1;
                lx <<= 1;
            }
        } else {
            ix = -1022;
            hx <<= 11;
            while hx > 0 {
                ix -= 1;
                hx <<= 1;
            }
        }
        return ix;
    }
    if hx < 0x7ff0_0000 {
        return (hx >> 20) - 1023;
    }
    if (hx ^ 0x7ff0_0000) as u32 | lo(x) == 0 {
        return i32::MAX;
    }
    FP_ILOGBNAN
}

/// `logb` (`dbl-64/s_logb.c`, which is `__builtin_logb`, the same).
pub fn logb(x: f64) -> f64 {
    let ix = i64_of(x) & i64::MAX;
    if ix == 0 {
        return -1.0 / x.abs();
    }
    let mut ex = ix >> 52;
    if ex == 0x7ff {
        return x * x;
    }
    if ex == 0 {
        let m = i64::from(ix.leading_zeros());
        ex -= m - 12;
    }
    (ex - 1023) as f64
}

/// `scalb` (`math/e_scalb_template.c`).
pub fn scalb(x: f64, f: f64) -> f64 {
    if x.is_nan() {
        return x * f;
    }
    if !f.is_finite() {
        if f.is_nan() || f > 0.0 {
            return x * f;
        }
        if x == 0.0 {
            return x;
        }
        return x / -f;
    }
    if f.abs() >= crate::hex::hf("0x1p31") || f64::from(f as i32) != f {
        if f.round_ties_even() != f {
            return (f - f) / (f - f);
        }
        return if f > 65000.0 {
            scalbn(x, 65000)
        } else {
            scalbn(x, -65000)
        };
    }
    scalbn(x, f as i32)
}

/// `significand` (`math/s_significand_template.c`).
pub fn significand(x: f64) -> f64 {
    // `-ilogb(x)` as C computes it: the negation of `INT_MIN` wraps.
    scalb(x, f64::from(ilogb(x).wrapping_neg()))
}

/// `remainder`, as jq's binary computes it: exact, and a zero takes the
/// sign of `x`. Measured: jq's `remainder` and `drem` differ in the sign
/// of a zero for a divisor below 2^-970, where glibc's code (`drem`)
/// answers `+0` for some negative `x`; jq's `remainder` answers as the
/// x87 `fprem1` does, so GCC built it inline.
pub fn remainder(x: f64, p: f64) -> f64 {
    let hx = hi(x);
    let hp = hi(p) & 0x7fff_ffff;
    let lp = lo(p);
    let ax = hx & 0x7fff_ffff;
    if hp as u32 | lp == 0
        || ax >= 0x7ff0_0000
        || (hp >= 0x7ff0_0000 && (hp - 0x7ff0_0000) as u32 | lp != 0)
    {
        return (x * p) / (x * p);
    }
    let r = drem(x, p);
    if r == 0.0 { 0.0_f64.copysign(x) } else { r }
}

/// `drem`, glibc's `remainder` (`dbl-64/e_remainder.c`, IBM's): exact,
/// but a divisor below 2^-970 is scaled by 2^128 and back, and that path
/// answers `+0` for some negative `x`.
pub fn drem(x: f64, y: f64) -> f64 {
    let big = words(0x4338_0000, 0);
    let t128 = words(0x47f0_0000, 0);
    let tm128 = words(0x37f0_0000, 0);
    let mut u = x;
    let kx = hi(x) & 0x7fff_ffff;
    let t = words(hi(y) & 0x7fff_ffff, lo(y));
    let ky = hi(t);
    if kx < 0x7fe0_0000 && ky < 0x7ff0_0000 && ky >= 0x0350_0000 {
        if kx + 0x0010_0000 < ky {
            return x;
        }
        if kx - 0x0150_0000 < ky {
            let z = x / t;
            let v = words(hi(t), 0);
            let d = (z + big) - big;
            let xx = (x - d * v) - d * (t - v);
            if d - z != 0.5 && d - z != -0.5 {
                return if xx != 0.0 {
                    xx
                } else if x > 0.0 {
                    0.0
                } else {
                    -0.0
                };
            }
            if xx.abs() > 0.5 * t {
                return if z > d { xx - t } else { xx + t };
            }
            return xx;
        }
        let mut r = 1.0 / t;
        let n = hi(t);
        let nn = (n & 0x7ff0_0000) + 0x0140_0000;
        let mut w = words(n, 0);
        let mut ww = t - w;
        let mut l = (kx - nn) & 0xfff0_0000_u32 as i32;
        let n1 = hi(ww);
        let m1 = hi(r);
        let mut z;
        let mut d;
        while l > 0 {
            r = words(m1 - l, lo(r));
            z = u * r;
            w = words(n + l, lo(w));
            ww = words(if n1 != 0 { n1 + l } else { n1 }, lo(ww));
            d = (z + big) - big;
            u = (u - d * w) - d * ww;
            l = (hi(u) & 0x7ff0_0000) - nn;
        }
        r = words(m1, lo(r));
        w = words(n, lo(w));
        ww = words(n1, lo(ww));
        z = u * r;
        d = (z + big) - big;
        u = (u - d * w) - d * ww;
        if u.abs() < 0.5 * t {
            return if u != 0.0 {
                u
            } else if x > 0.0 {
                0.0
            } else {
                -0.0
            };
        }
        if u.abs() > 0.5 * t {
            return if d > z { u + t } else { u - t };
        }
        z = u / t;
        d = (z + big) - big;
        return (u - d * w) - d * ww;
    }
    if kx < 0x7fe0_0000 && ky < 0x7ff0_0000 && (ky > 0 || lo(t) != 0) {
        let y = y.abs() * t128;
        let z = drem(x, y) * t128;
        return drem(z, y) * tm128;
    }
    if (kx & 0x7ff0_0000) == 0x7fe0_0000 && ky < 0x7ff0_0000 && (ky > 0 || lo(t) != 0) {
        let y = y.abs();
        let z = 2.0 * drem(0.5 * x, y);
        let d = z.abs();
        if d <= (d - y).abs() {
            return z;
        }
        if d == y {
            return 0.0 * x;
        }
        return if z > 0.0 { z - y } else { z + y };
    }
    if (ky == 0 && lo(t) == 0)
        || kx >= 0x7ff0_0000
        || ky > 0x7ff0_0000
        || (ky == 0x7ff0_0000 && lo(t) != 0)
    {
        return (x * y) / (x * y);
    }
    x
}

/// `fmax`. Measured on jq 1.8.1: of two equal values (`-0` and `0`) it
/// answers the first, and of a number and a NaN the number.
pub fn fmax(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return if y.is_nan() {
            if x.is_nan() { x + y } else { x }
        } else {
            y
        };
    }
    if y > x { y } else { x }
}

/// `fmin`, as [`fmax`].
pub fn fmin(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return if y.is_nan() {
            if x.is_nan() { x + y } else { x }
        } else {
            y
        };
    }
    if y < x { y } else { x }
}

/// `fdim` (`math/s_fdim_template.c`).
pub fn fdim(x: f64, y: f64) -> f64 {
    if x <= y {
        return 0.0;
    }
    x - y
}

/// `nextafter` (`math/s_nextafter.c`); `nexttoward` of a double is the
/// same.
pub fn nextafter(x: f64, y: f64) -> f64 {
    let (mut hx, mut lx) = (hi(x), lo(x));
    let (hy, ly) = (hi(y), lo(y));
    let ix = hx & 0x7fff_ffff;
    let iy = hy & 0x7fff_ffff;
    if (ix >= 0x7ff0_0000 && ((ix - 0x7ff0_0000) as u32 | lx) != 0)
        || (iy >= 0x7ff0_0000 && ((iy - 0x7ff0_0000) as u32 | ly) != 0)
    {
        return x + y;
    }
    if x == y {
        return y;
    }
    if ix as u32 | lx == 0 {
        return words((hy as u32 & 0x8000_0000) as i32, 1);
    }
    let down = if hx >= 0 {
        hx > hy || (hx == hy && lx > ly)
    } else {
        hy >= 0 || hx > hy || (hx == hy && lx > ly)
    };
    if down {
        if lx == 0 {
            hx -= 1;
        }
        lx = lx.wrapping_sub(1);
    } else {
        lx = lx.wrapping_add(1);
        if lx == 0 {
            hx += 1;
        }
    }
    words(hx, lx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_of_zero() {
        assert!(fmax(-0.0, 0.0).is_sign_negative());
        assert!(fmax(0.0, -0.0).is_sign_positive());
        assert!(fmin(-0.0, 0.0).is_sign_negative());
        assert!(modf(-0.5).1.is_sign_negative());
        assert!(modf(-3.0).0.is_sign_negative());
        assert!(remainder(-4.0, 2.0).is_sign_negative());
    }

    #[test]
    fn edges() {
        assert_eq!(significand(0.0), 0.0);
        assert_eq!(significand(12.0), 1.5);
        assert_eq!(
            scalb(crate::hex::hf("0x1p-1022"), 1073.0),
            crate::hex::hf("0x1p51")
        );
        assert_eq!(scalbln(-0.5, i64::MIN), -0.0);
        assert_eq!(frexp(-3.7099e-319).1, -1057);
        assert_eq!(remainder(5.0, 3.0), -1.0);
        assert_eq!(remainder(7.0, 2.0), -1.0);
        assert_eq!(nextafter(0.0, -1.0), -f64::from_bits(1));
        assert_eq!(ilogb(0.0), i32::MIN);
        assert_eq!(logb(f64::from_bits(1)), -1074.0);
    }
}

// Rust guideline compliant 2026-05-18
