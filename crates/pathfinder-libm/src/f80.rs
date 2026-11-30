// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later OR MIT

//! The x87's 80-bit `long double`, in software, for the few double
//! functions x86-64's glibc computes with it.
//!
//! x86-64's sysdeps put `ieee754/ldbl-96` before `ieee754/dbl-64`, so the
//! double `__gamma_product` and `__lgamma_product` that `tgamma` and
//! `lgamma` call are ldbl-96's, which multiply and divide in `long double`.
//! This is that arithmetic: a 64-bit significand, each operation rounded
//! to nearest with ties to even, as the x87 does at its default precision.
//! The values those functions see are far from the format's limits, so
//! there are no subnormals or infinities here; a conversion back to
//! double does handle the double's subnormals.

/// A finite `long double`: `(-1)^neg · man · 2^(exp - 63)`, `man`'s top
/// bit set unless the value is zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct F80 {
    neg: bool,
    exp: i32,
    man: u64,
}

impl F80 {
    const ZERO: Self = Self {
        neg: false,
        exp: 0,
        man: 0,
    };

    /// `(long double) x`, exact.
    pub fn from_f64(x: f64) -> Self {
        let b = x.to_bits();
        let neg = b >> 63 != 0;
        let e = ((b >> 52) & 0x7ff) as i32;
        let f = b & ((1 << 52) - 1);
        if e == 0 && f == 0 {
            return Self { neg, ..Self::ZERO };
        }
        let (m, e) = if e == 0 {
            (f, -1022 - 52)
        } else {
            (f | 1 << 52, e - 1023 - 52)
        };
        // m · 2^e with m < 2^53: move m's top bit to bit 63.
        let lz = m.leading_zeros() as i32;
        Self {
            neg,
            exp: e + 63 - lz,
            man: m << lz,
        }
    }

    /// `(long double) i`, exact.
    pub fn from_i32(i: i32) -> Self {
        Self::from_f64(f64::from(i))
    }

    /// The value `(-1)^neg · w · 2^e`, rounded to 64 bits, `sticky` set if
    /// any bit below `w` was lost before.
    fn round(neg: bool, w: u128, e: i32, sticky: bool) -> Self {
        if w == 0 {
            return Self { neg, ..Self::ZERO };
        }
        let lz = w.leading_zeros() as i32;
        let w = w << lz;
        let mut man = (w >> 64) as u64;
        let low = w as u64;
        let half = 1u64 << 63;
        let mut exp = e + 127 - lz;
        if low > half || (low == half && (sticky || man & 1 == 1)) {
            man = man.wrapping_add(1);
            if man == 0 {
                man = half;
                exp += 1;
            }
        }
        Self { neg, exp, man }
    }

    /// `self + other`, rounded.
    pub fn add(self, other: Self) -> Self {
        if self.man == 0 {
            return other;
        }
        if other.man == 0 {
            return self;
        }
        let (a, b) = if self.exp >= other.exp {
            (self, other)
        } else {
            (other, self)
        };
        // Both significands at bit 125, b shifted right to a's exponent.
        let wa = u128::from(a.man) << 62;
        let shift = (a.exp - b.exp) as u32;
        let wb0 = u128::from(b.man) << 62;
        let (wb, sticky) = if shift >= 126 {
            (0, true)
        } else {
            (wb0 >> shift, wb0 & ((1u128 << shift) - 1) != 0)
        };
        let e = a.exp - 125;
        if a.neg == b.neg {
            return Self::round(a.neg, wa + wb, e, sticky);
        }
        // A shifted subtrahend is below 2^125, so `wa >= wb`, strictly
        // when bits were lost; those borrow from the difference.
        let (neg, d) = if wa >= wb {
            (a.neg, wa - wb - u128::from(sticky))
        } else {
            (b.neg, wb - wa)
        };
        if d == 0 && !sticky {
            return Self::ZERO;
        }
        Self::round(neg, d, e, sticky)
    }

    /// `self - other`, rounded.
    pub fn sub(self, other: Self) -> Self {
        self.add(Self {
            neg: !other.neg,
            ..other
        })
    }

    /// `self * other`, rounded.
    pub fn mul(self, other: Self) -> Self {
        let neg = self.neg != other.neg;
        if self.man == 0 || other.man == 0 {
            return Self { neg, ..Self::ZERO };
        }
        let w = u128::from(self.man) * u128::from(other.man);
        Self::round(neg, w, self.exp + other.exp - 126, false)
    }

    /// `self / other`, rounded; `other` is not zero.
    pub fn div(self, other: Self) -> Self {
        let neg = self.neg != other.neg;
        if self.man == 0 {
            return Self { neg, ..Self::ZERO };
        }
        let a = u128::from(self.man) << 64;
        let b = u128::from(other.man);
        let q1 = a / b;
        let r1 = a % b;
        let q2 = (r1 << 64) / b;
        let r2 = (r1 << 64) % b;
        // q1 · 2^64 + q2 is the quotient to 128 fraction bits; keep its
        // top bits and fold the rest into the sticky bit.
        let w = (q1 << 62) | (q2 >> 2);
        let sticky = q2 & 3 != 0 || r2 != 0;
        Self::round(neg, w, self.exp - other.exp - 64 - 62, sticky)
    }

    /// `(double) self`: to nearest, ties to even.
    pub fn to_f64(self) -> f64 {
        let sign = if self.neg { 1u64 << 63 } else { 0 };
        if self.man == 0 {
            return f64::from_bits(sign);
        }
        // Bits of `man` below the double's last place: 11 for a normal
        // result, more for a subnormal one (units of 2^-1074).
        let drop = 11 + (-1022 - self.exp).max(0) as u32;
        if drop > 64 {
            return f64::from_bits(sign);
        }
        let w = u128::from(self.man);
        let mut m = (w >> drop) as u64;
        let rest = w & ((1u128 << drop) - 1);
        let half = 1u128 << (drop - 1);
        if rest > half || (rest == half && m & 1 == 1) {
            m += 1;
        }
        if self.exp < -1022 {
            // A carry into 2^52 is the smallest normal, spelt the same.
            return f64::from_bits(sign | m);
        }
        let mut e = self.exp;
        if m == 1 << 53 {
            m >>= 1;
            e += 1;
        }
        if e > 1023 {
            return f64::from_bits(sign | 0x7ff0_0000_0000_0000);
        }
        f64::from_bits(sign | (((e + 1023) as u64) << 52) | (m & ((1 << 52) - 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::F80;

    #[test]
    fn rounds_as_the_x87() {
        let x = |v: f64| F80::from_f64(v);
        assert_eq!(x(1.5).add(x(2.25)).to_f64(), 3.75);
        assert_eq!(x(1.0).div(x(3.0)).mul(x(3.0)).to_f64(), 1.0);
        // 1 + 2^-64 is a tie in 64 bits: to even, so 1.
        let tiny = x(crate::hex::hf("0x1p-64"));
        assert_eq!(x(1.0).add(tiny).sub(x(1.0)).to_f64(), 0.0);
        // 1 + 2^-63 is exact in 64 bits, not in 53.
        let ulp = x(crate::hex::hf("0x1p-63"));
        assert_eq!(
            x(1.0).add(ulp).sub(x(1.0)).to_f64(),
            crate::hex::hf("0x1p-63")
        );
        assert_eq!(x(1.0).add(ulp).to_f64(), 1.0);
        assert_eq!(x(-6.0).div(x(4.0)).to_f64(), -1.5);
        assert_eq!(x(f64::from_bits(1)).to_f64(), f64::from_bits(1));
    }
}

// Rust guideline compliant 2026-05-18
