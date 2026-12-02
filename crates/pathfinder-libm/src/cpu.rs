// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later OR MIT

//! Which build of a function glibc runs (`IFUNC_SELECTOR`).
//!
//! On x86-64 glibc builds `sin`, `exp`, `log` and their kin twice, once as
//! for any x86-64 and once with `-mfma -mavx2`, and picks the FMA build
//! when the processor has FMA and AVX2 (`ifunc-fma.h`,
//! `ifunc-avx-fma4.h`). The two differ in the last bit now and then, so
//! jq's answer depends on the processor, and this chooses as glibc does,
//! once. `GLIBC_TUNABLES`'s `glibc.cpu.hwcaps` can mask either feature
//! (`-AVX2`, `-FMA`) for glibc, and is read the same way here.
//!
//! glibc's FMA4 build (AMD processors with FMA4 and no AVX2) is not
//! reproduced: there this answers as glibc's SSE2 build. Elsewhere than
//! x86-64, it answers as the SSE2 build too.

use std::sync::OnceLock;

/// Whether glibc would run its FMA builds here.
pub fn fma() -> bool {
    static FMA: OnceLock<bool> = OnceLock::new();
    *FMA.get_or_init(|| {
        let tunables = std::env::var_os("GLIBC_TUNABLES");
        let masked = |name: &str| {
            tunables
                .as_deref()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|t| masks(t, name))
        };
        detected() && !masked("AVX2") && !masked("FMA")
    })
}

#[cfg(target_arch = "x86_64")]
fn detected() -> bool {
    std::is_x86_feature_detected!("fma") && std::is_x86_feature_detected!("avx2")
}

#[cfg(not(target_arch = "x86_64"))]
fn detected() -> bool {
    false
}

/// Whether `tunables` (`name=value:name=value`) masks `feature` in
/// `glibc.cpu.hwcaps` (a comma-separated list, `-NAME` to mask).
fn masks(tunables: &str, feature: &str) -> bool {
    tunables
        .split(':')
        .filter_map(|t| t.strip_prefix("glibc.cpu.hwcaps="))
        .flat_map(|v| v.split(','))
        .any(|f| f.strip_prefix('-') == Some(feature))
}

#[cfg(test)]
mod tests {
    use super::masks;

    #[test]
    fn reads_hwcaps() {
        let t = "glibc.malloc.check=3:glibc.cpu.hwcaps=-AVX2,-FMA,-FMA4";
        assert!(masks(t, "AVX2") && masks(t, "FMA"));
        assert!(!masks(t, "AVX"));
        assert!(!masks("glibc.cpu.hwcaps=AVX2", "AVX2"));
    }
}

// Rust guideline compliant 2026-05-18
