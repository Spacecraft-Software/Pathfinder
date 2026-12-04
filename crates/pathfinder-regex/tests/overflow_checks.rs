// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later OR MIT

//! The Steelbore Standard's §3.2.2 canary: a build with overflow checks off
//! fails here instead of passing quietly.
//!
//! A `RUSTFLAGS` carrying `-C opt-level` turns overflow checks off in every
//! `cargo test` it reaches, and a transcription of C's unsigned arithmetic
//! that forgot to wrap then passes where CI's build panics: T-084 and T-089
//! did, and the fuzzer found them. `cfg(overflow_checks)` is unstable, so the
//! check is what an overflow does.

#[test]
fn overflow_checks_are_on() {
    // This binary holds this one test, so silencing the process-wide panic
    // hook hides no other test's panic; it keeps the expected one out of
    // `--nocapture` logs.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let sum =
        std::panic::catch_unwind(|| std::hint::black_box(u8::MAX) + std::hint::black_box(1_u8));
    std::panic::set_hook(hook);
    sum.expect_err(
        "overflow checks are off in this build (Standard §3.2.2): a RUSTFLAGS \
         with -C opt-level, or a profile that turns them off",
    );
}

// Rust guideline compliant 2026-05-18
