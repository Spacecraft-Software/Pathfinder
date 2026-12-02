// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later OR MIT

//! Searches as `tools/onig-retry.c` searches with Oniguruma, for
//! `tools/regex-retry-diff.py`: one case a line on stdin, `PATTERN TEXT
//! FLAGS LIMIT` (pattern and text in hex, `-` when empty, flags jq's
//! letters or `-`), and
//! one answer a line on stdout: `match START END ...` (the match, then each
//! group, `-1 -1` if unset), `none`, `error MESSAGE`
//! (the search gave up) or `compile MESSAGE`.

use std::fmt::Write as _;
use std::io::{BufRead as _, Write as _};

use pathfinder_regex::{Options, Regex};

/// The bytes `hex` spells, or `None` if it is not hex.
fn unhex(hex: &str) -> Option<Vec<u8>> {
    if hex == "-" {
        return Some(Vec::new());
    }
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect()
}

/// The answer to one case line.
fn answer(line: &str) -> String {
    let mut fields = line.split(' ');
    let (Some(pattern), Some(text), Some(flags), Some(limit)) = (
        fields.next().and_then(unhex),
        fields.next().and_then(unhex),
        fields.next(),
        fields.next().and_then(|l| l.parse::<u64>().ok()),
    ) else {
        return "bad case".to_owned();
    };
    let flags = if flags == "-" { "" } else { flags };
    let Ok(options) = Options::from_flags(flags) else {
        return "bad flags".to_owned();
    };
    let mut re = match Regex::new(&pattern, options) {
        Ok(re) => re,
        Err(e) => return format!("compile {e}"),
    };
    re.set_retry_limit(limit);
    match re.search(&text, 0) {
        Ok(Some(region)) => {
            let mut out = "match".to_owned();
            for r in &region {
                match r {
                    Some((start, end)) => {
                        let _ = write!(out, " {start} {end}");
                    }
                    None => out.push_str(" -1 -1"),
                }
            }
            out
        }
        Ok(None) => "none".to_owned(),
        Err(e) => format!("error {e}"),
    }
}

fn main() -> std::io::Result<()> {
    // `--dump PATTERN`: the compiled program, to compare with Oniguruma's
    // `ONIG_DEBUG_COMPILE` listing.
    let args: Vec<String> = std::env::args().collect();
    if let [_, flag, pattern] = args.as_slice()
        && flag == "--dump"
    {
        match Regex::new(pattern.as_bytes(), Options::default()) {
            Ok(re) => println!("{re:#?}"),
            Err(e) => println!("compile {e}"),
        }
        return Ok(());
    }
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for line in stdin.lock().lines() {
        writeln!(out, "{}", answer(&line?))?;
    }
    out.flush()
}

// Rust guideline compliant 2026-05-18
