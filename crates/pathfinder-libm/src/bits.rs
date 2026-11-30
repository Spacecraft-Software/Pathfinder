// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later OR MIT

//! glibc's word access (`math_private.h`): a double as its two 32-bit
//! halves, the high one signed as `int32_t` reads it.

/// `GET_HIGH_WORD`: the sign, exponent and top of the mantissa.
pub const fn hi(x: f64) -> i32 {
    (x.to_bits() >> 32) as u32 as i32
}

/// `GET_LOW_WORD`.
pub const fn lo(x: f64) -> u32 {
    x.to_bits() as u32
}

/// `INSERT_WORDS`.
pub const fn words(hi: i32, lo: u32) -> f64 {
    f64::from_bits(((hi as u32 as u64) << 32) | lo as u64)
}

/// `SET_HIGH_WORD`.
pub const fn with_hi(x: f64, hi: i32) -> f64 {
    words(hi, lo(x))
}

/// `SET_LOW_WORD`.
pub const fn with_lo(x: f64, lo: u32) -> f64 {
    words(hi(x), lo)
}

/// `EXTRACT_WORDS64`, signed as `int64_t`.
pub const fn i64_of(x: f64) -> i64 {
    x.to_bits() as i64
}

/// `INSERT_WORDS64`.
pub const fn of_i64(i: i64) -> f64 {
    f64::from_bits(i as u64)
}

/// `asuint64`.
pub const fn u64_of(x: f64) -> u64 {
    x.to_bits()
}

/// `asdouble`.
pub const fn of_u64(i: u64) -> f64 {
    f64::from_bits(i)
}

/// `top12`: the sign and exponent.
pub const fn top12(x: f64) -> u32 {
    (x.to_bits() >> 52) as u32
}

/// A multiply-add as GCC builds it: fused (`vfmadd`) in glibc's FMA
/// builds, two roundings in the others.
#[inline(always)]
pub fn mla<const FMA: bool>(a: f64, b: f64, c: f64) -> f64 {
    if FMA { a.mul_add(b, c) } else { a * b + c }
}

// Rust guideline compliant 2026-05-18
