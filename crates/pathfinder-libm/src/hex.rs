// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later OR MIT

//! C's hexadecimal floating literals, read at compile time.
//!
//! glibc writes its constants as `0x1.62e42fefa39efp-1`; Rust has no such
//! literal. [`hf`] reads one in a `const`, so a constant is transcribed as
//! glibc spells it, and a literal that is not exactly a double fails the
//! build instead of rounding.

/// The double a C hexadecimal floating literal spells, which must be exact.
pub const fn hf(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = 0;
    let neg = b[0] == b'-';
    if neg || b[0] == b'+' {
        i = 1;
    }
    assert!(
        b[i] == b'0' && (b[i + 1] == b'x' || b[i + 1] == b'X'),
        "not hexadecimal"
    );
    i += 2;
    let mut m: u64 = 0;
    let mut e: i32 = 0;
    let mut point = false;
    while i < b.len() && b[i] != b'p' && b[i] != b'P' {
        let c = b[i];
        if c == b'.' {
            point = true;
        } else {
            let d = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => panic!("not a hexadecimal digit"),
            };
            if m >> 60 != 0 {
                // A digit past 64 bits must be a zero.
                assert!(d == 0, "too many digits");
                if !point {
                    e += 4;
                }
            } else {
                m = m * 16 + d as u64;
                if point {
                    e -= 4;
                }
            }
        }
        i += 1;
    }
    assert!(i < b.len(), "no exponent");
    i += 1;
    let mut eneg = false;
    if b[i] == b'-' || b[i] == b'+' {
        eneg = b[i] == b'-';
        i += 1;
    }
    let mut p: i32 = 0;
    while i < b.len() {
        assert!(b[i].is_ascii_digit(), "not a decimal exponent");
        p = p * 10 + (b[i] - b'0') as i32;
        i += 1;
    }
    e += if eneg { -p } else { p };
    let sign = if neg { 1u64 << 63 } else { 0 };
    if m == 0 {
        return f64::from_bits(sign);
    }
    // m · 2^e with m's top bit moved to bit 52.
    let len = 64 - m.leading_zeros() as i32;
    if len > 53 {
        let sh = len - 53;
        assert!(m & ((1 << sh) - 1) == 0, "not exactly a double");
        m >>= sh;
        e += sh;
    } else {
        m <<= 53 - len;
        e -= 53 - len;
    }
    let biased = e + 52 + 1023;
    let bits = if biased >= 1 {
        assert!(biased < 0x7ff, "too large");
        ((biased as u64) << 52) | (m & ((1 << 52) - 1))
    } else {
        let sh = 1 - biased;
        assert!(sh < 64 && m & ((1 << sh) - 1) == 0, "not exactly a double");
        m >> sh
    };
    f64::from_bits(sign | bits)
}

#[cfg(test)]
mod tests {
    use super::hf;

    #[test]
    fn reads_c_literals() {
        assert_eq!(hf("0x1p0"), 1.0);
        assert_eq!(hf("0x1.8p52"), 6_755_399_441_055_744.0);
        assert_eq!(hf("-0x1.62e42fefa39efp-1"), -core::f64::consts::LN_2);
        assert_eq!(hf("0x1p-1074"), f64::from_bits(1));
        assert_eq!(hf("0x1.fffffffffffffp1023"), f64::MAX);
        assert_eq!(hf("0x0.8p-1022"), f64::from_bits(1 << 51));
        assert_eq!(hf("0x1.71547652b82fep0"), core::f64::consts::LOG2_E);
        assert!(hf("-0x0p0").is_sign_negative());
    }
}

// Rust guideline compliant 2026-05-18
