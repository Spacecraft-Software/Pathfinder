// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later OR MIT

//! The math functions of glibc 2.39's libm, as jq 1.8.1's release binary
//! computes them (PLAN P-082).
//!
//! jq's math builtins call the C library (`src/libm.h`), and its release
//! binary links glibc 2.39 statically, so what `sin` or `tgamma` answers
//! is what glibc's code computes, to the last bit. This crate is that
//! code in Rust: Sun's fdlibm functions as glibc keeps them, Arm's `exp`,
//! `log` and `pow`, IBM's accurate `sin`, `cos`, `tan`, `asin`, `acos`,
//! `atan` and `atan2`, and glibc's own `tgamma`, `lgamma`, `cbrt` and
//! `hypot`, each with its tables. Where glibc builds a function a second
//! time for processors with FMA, that build is here too, and chosen as
//! glibc chooses it ([`cpu`]).
//!
//! The rounding mode is always to nearest, as jq never changes it, so the
//! rounding-mode guards glibc puts around some functions are left out;
//! `errno` and the floating-point exceptions are not kept either, as jq
//! reads neither.
//!
//! ```
//! assert_eq!(pathfinder_libm::lgamma(-12.0), f64::INFINITY);
//! assert_eq!(pathfinder_libm::nearbyint(-342.5), -342.0);
//! ```

#![allow(
    clippy::approx_constant,
    clippy::assign_op_pattern,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::doc_markdown,
    clippy::eq_op,
    clippy::excessive_precision,
    clippy::float_cmp,
    clippy::inline_always,
    clippy::manual_range_contains,
    clippy::many_single_char_names,
    clippy::must_use_candidate,
    clippy::needless_late_init,
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::unreadable_literal,
    clippy::verbose_bit_mask,
    reason = "a transcription of glibc's C, with Sun's notice verbatim: its casts, exact float comparisons, \
              `x - x`, literals, names and function lengths are the code's own"
)]

mod asin;
mod atan;
mod bessel;
mod bits;
mod cpu;
mod erf;
mod exact;
mod exp;
mod expm1;
mod f80;
mod gamma;
mod hex;
mod hyper;
mod log;
mod pow;
mod sin;
mod tables;
mod tan;

pub use bessel::{j0, j1, jn, y0, y1, yn};
pub use erf::{erf, erfc};
pub use hyper::{acosh, asinh, atanh, cbrt, cosh, hypot, log10, sinh, tanh};

pub use exact::{
    drem, fdim, fmax, fmin, frexp, ilogb, ldexp, logb, modf, nextafter, remainder, scalb, scalbln,
    scalbn, significand,
};

/// `nexttoward` of a double: jq's argument is a double, so it is
/// `nextafter`.
pub fn nexttoward(x: f64, y: f64) -> f64 {
    nextafter(x, y)
}

/// `fabs`.
pub fn fabs(x: f64) -> f64 {
    x.abs()
}

/// `copysign`.
pub fn copysign(x: f64, y: f64) -> f64 {
    x.copysign(y)
}

/// `sqrt`, correctly rounded.
pub fn sqrt(x: f64) -> f64 {
    x.sqrt()
}

/// `fma`, correctly rounded.
pub fn fma(x: f64, y: f64, z: f64) -> f64 {
    x.mul_add(y, z)
}

/// `fmod`, exact.
pub fn fmod(x: f64, y: f64) -> f64 {
    x % y
}

/// `floor`.
pub fn floor(x: f64) -> f64 {
    x.floor()
}

/// `ceil`.
pub fn ceil(x: f64) -> f64 {
    x.ceil()
}

/// `trunc`.
pub fn trunc(x: f64) -> f64 {
    x.trunc()
}

/// `round`: half away from zero.
pub fn round(x: f64) -> f64 {
    x.round()
}

/// `rint`: to nearest, half to even, in jq's rounding mode.
pub fn rint(x: f64) -> f64 {
    x.round_ties_even()
}

/// `nearbyint`: `rint` without the inexact exception.
pub fn nearbyint(x: f64) -> f64 {
    x.round_ties_even()
}

/// Runs glibc's FMA build of a function where glibc would ([`cpu::fma`]).
macro_rules! dispatch {
    ($m: ident :: $f: ident, $($x: expr),*) => {
        if cpu::fma() { $m::$f::<true>($($x),*) } else { $m::$f::<false>($($x),*) }
    };
}

/// `exp`.
pub fn exp(x: f64) -> f64 {
    dispatch!(exp::exp, x)
}

/// `exp2`.
pub fn exp2(x: f64) -> f64 {
    exp::exp2(x)
}

/// `exp10`.
pub fn exp10(x: f64) -> f64 {
    exp::exp10(x)
}

/// `expm1`.
pub fn expm1(x: f64) -> f64 {
    dispatch!(expm1::expm1, x)
}

/// `log1p`.
pub fn log1p(x: f64) -> f64 {
    dispatch!(expm1::log1p, x)
}

/// `sin`.
pub fn sin(x: f64) -> f64 {
    dispatch!(sin::sin, x)
}

/// `cos`.
pub fn cos(x: f64) -> f64 {
    dispatch!(sin::cos, x)
}

/// `sincos`: glibc's own, which `j0` and the other Bessel functions call.
pub fn sincos(x: f64) -> (f64, f64) {
    dispatch!(sin::sincos, x)
}

/// `tan`.
pub fn tan(x: f64) -> f64 {
    dispatch!(tan::tan, x)
}

/// `log`.
pub fn log(x: f64) -> f64 {
    dispatch!(log::log, x)
}

/// `log2`.
pub fn log2(x: f64) -> f64 {
    dispatch!(log::log2, x)
}

/// `gamma`: glibc's is `lgamma`.
pub fn gamma(x: f64) -> f64 {
    lgamma(x)
}

pub use gamma::{lgamma_r, tgamma};

/// `lgamma`.
pub fn lgamma(x: f64) -> f64 {
    lgamma_r(x).0
}

/// `asin`.
pub fn asin(x: f64) -> f64 {
    dispatch!(asin::asin, x)
}

/// `acos`.
pub fn acos(x: f64) -> f64 {
    dispatch!(asin::acos, x)
}

/// `atan`.
pub fn atan(x: f64) -> f64 {
    dispatch!(atan::atan, x)
}

/// `atan2`.
pub fn atan2(y: f64, x: f64) -> f64 {
    dispatch!(atan::atan2, y, x)
}

/// `pow`.
pub fn pow(x: f64, y: f64) -> f64 {
    dispatch!(pow::pow, x, y)
}

// Rust guideline compliant 2026-05-18
