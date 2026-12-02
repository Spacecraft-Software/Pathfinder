// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later OR MIT

//! The parsed pattern: Oniguruma's node kinds (`regparse.h`), with the
//! options that were on where each node was written already applied.

/// A character class (`CClassNode`): a bitset for the codes Oniguruma keeps
/// as single bytes, sorted ranges for the rest, and the negation.
///
/// Which part a code lives in follows Oniguruma: in UTF-8 a code below
/// 0x80, or a crude byte (`\xHH`, an octal escape), is a single byte; any
/// other code point is multibyte, and a range written `[a-é]` lands in
/// both. How a character is looked up depends on which parts the class
/// has (`OP_CCLASS*`, in [`crate::exec`]). `Perl_NG` has no class set
/// operations, so a class is never combined with another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Class {
    pub bits: [u64; 4],
    pub ranges: Vec<(u32, u32)>,
    pub not: bool,
}

impl Class {
    pub fn set_bit(&mut self, b: u32) {
        self.bits[(b >> 6) as usize] |= 1 << (b & 63);
    }

    pub fn bit(&self, b: u32) -> bool {
        b < 256 && self.bits[(b >> 6) as usize] & (1 << (b & 63)) != 0
    }

    pub fn set_bits(&mut self, from: u32, to: u32) {
        for b in from..=to.min(0xff) {
            self.set_bit(b);
        }
    }

    /// Adds `from..=to` to the ranges, merging (`add_code_range_to_buf`).
    pub fn add_range(&mut self, from: u32, to: u32) {
        let (from, to) = if from <= to { (from, to) } else { (to, from) };
        // Ranges mostly come in ascending order (a ctype's table): one that
        // starts at or past the last range's start is appended or merged
        // into it, keeping a class of `\w`'s ranges linear to build.
        match self.ranges.last_mut() {
            None => {
                self.ranges.push((from, to));
                return;
            }
            Some(last) if last.1.saturating_add(1) < from => {
                self.ranges.push((from, to));
                return;
            }
            Some(last) if last.0 <= from => {
                last.1 = last.1.max(to);
                return;
            }
            Some(_) => {}
        }
        // The ranges are sorted, disjoint and never adjacent, so those the
        // new one touches are one run, `start..end`, found by two binary
        // searches and replaced in place. Rebuilding the whole list instead
        // made a 28 KB `(?i)` class take 25 times jq's time (M24 fuzzing).
        let start = self
            .ranges
            .partition_point(|&(_, b)| b.saturating_add(1) < from);
        let end = self
            .ranges
            .partition_point(|&(a, _)| a <= to.saturating_add(1));
        let merged = match self.ranges.get(start..end) {
            Some([first, .., last]) => (from.min(first.0), to.max(last.1)),
            Some([only]) => (from.min(only.0), to.max(only.1)),
            _ => (from, to),
        };
        self.ranges.splice(start..end, [merged]);
    }

    /// Adds ranges sorted by their start, as many `add_range` calls would,
    /// in one merge: a class given `\w` a thousand times (`[\w\w…`) stays
    /// linear in the ranges.
    pub fn add_sorted_ranges(&mut self, new: &[(u32, u32)]) {
        let after = |l: &(u32, u32)| new.first().is_none_or(|n| l.0 <= n.0);
        if self.ranges.last().is_none_or(after) {
            for &(from, to) in new {
                self.add_range(from, to);
            }
            return;
        }
        let old = core::mem::take(&mut self.ranges);
        let mut out: Vec<(u32, u32)> = Vec::with_capacity(old.len() + new.len());
        let (mut i, mut j) = (0, 0);
        while i < old.len() || j < new.len() {
            let next = if j >= new.len() || (i < old.len() && old[i].0 <= new[j].0) {
                i += 1;
                old[i - 1]
            } else {
                j += 1;
                new[j - 1]
            };
            match out.last_mut() {
                Some(last) if next.0 <= last.1.saturating_add(1) => last.1 = last.1.max(next.1),
                _ => out.push(next),
            }
        }
        self.ranges = out;
    }

    /// Membership before the negation.
    pub fn holds(&self, code: u32, len: usize) -> bool {
        if len > 1 || code >= 256 {
            crate::unicode::in_ranges(&self.ranges, code)
        } else {
            self.bit(code)
        }
    }

    /// Membership before the negation of a code point written as UTF-8
    /// (`onig_is_code_in_cc`).
    pub fn holds_code(&self, code: u32) -> bool {
        self.holds(code, crate::enc::code_len(code).unwrap_or(1))
    }

    /// Adds a code point where its UTF-8 length puts it
    /// (`ADD_CODE_INTO_CC`).
    pub fn add_code(&mut self, code: u32) {
        if crate::enc::code_len(code) == Some(1) {
            self.set_bit(code);
        } else {
            self.add_range(code, code);
        }
    }
}

/// Anchors (`ANCR_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    BeginBuf,
    BeginLine,
    BeginPosition,
    EndBuf,
    SemiEndBuf,
    EndLine,
    WordBoundary,
    NoWordBoundary,
    TextSegmentBoundary,
    NoTextSegmentBoundary,
}

/// A node of the pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Empty,
    /// Literal bytes, case-insensitive when `icase`.
    Str {
        bytes: Vec<u8>,
        icase: bool,
    },
    Class(Box<Class>),
    /// `\w`, `\W` and `\p{Word}` (a ctype node, not a class).
    Word {
        not: bool,
    },
    /// `.`; `multiline` lets it match a newline.
    Any {
        multiline: bool,
    },
    Anchor(Anchor),
    /// Lookahead and lookbehind, positive or negative, as parsed.
    Look {
        behind: bool,
        not: bool,
        body: Box<Node>,
    },
    /// A lookbehind once tuned: its body matches exactly `chars`
    /// characters, ending where the lookbehind stands.
    LookBehind {
        not: bool,
        chars: u32,
        body: Box<Node>,
    },
    List(Vec<Node>),
    Alt(Vec<Node>),
    Quant {
        body: Box<Node>,
        lower: u32,
        /// `None` for no upper bound.
        upper: Option<u32>,
        greedy: bool,
        /// The string a match of the body begins with, set by tuning
        /// (`head_exact`): a greedy repeat pushes its way out only where
        /// the text begins with it (`OP_PUSH_OR_JUMP_EXACT1`).
        head_exact: Option<Box<[u8]>>,
        /// The string what follows the repeat begins with, set by tuning
        /// (`next_head_exact`): a greedy unbounded repeat pushes its way
        /// out only where the text begins with it (`OP_PUSH_IF_PEEK_NEXT`,
        /// `OP_ANYCHAR_STAR_PEEK_NEXT`).
        next_head_exact: Option<Box<[u8]>>,
    },
    /// `(?>…)`, and a possessive quantifier.
    Atomic(Box<Node>),
    /// A capture group, numbered from 1.
    Capture {
        num: usize,
        body: Box<Node>,
    },
    /// An option group `(?i:…)` (`BAG_OPTION`), and a group at the head of
    /// an if-else branch (a list); a plain `(?:…)` is its body.
    Group(Box<Node>),
    /// `\1`, `\k<name>`: the first of the groups that is set and matches;
    /// `icase` compares case-insensitively, `level` is `\k<n+level>`;
    /// `recursive` when written inside a group it names
    /// (`ND_IS_RECURSION`).
    Backref {
        groups: Vec<usize>,
        icase: bool,
        level: Option<i32>,
        recursive: bool,
    },
    /// `(?(n)…)`'s condition: whether any of the groups has matched.
    BackrefCheck {
        groups: Vec<usize>,
    },
    /// `(?(cond)then|else)`; the condition is atomic.
    IfElse {
        cond: Box<Node>,
        then: Option<Box<Node>>,
        els: Option<Box<Node>>,
    },
    /// `\K`.
    Keep,
    /// A node that never matches (`onig_node_reset_fail`, a gimmick): what
    /// a negative lookbehind of nothing becomes.
    Fail,
}

impl Node {
    /// A repeat as parsed, before tuning sets what it begins with.
    pub fn quant(body: Self, lower: u32, upper: Option<u32>, greedy: bool) -> Self {
        Self::Quant {
            body: Box::new(body),
            lower,
            upper,
            greedy,
            head_exact: None,
            next_head_exact: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Class;

    /// `add_sorted_ranges` is `add_range` over each range, whatever the
    /// class held before: before, after, around or across the new ones.
    #[test]
    fn sorted_ranges_merge_as_add_range_does() {
        let new = [
            (0x100, 0x120),
            (0x122, 0x130),
            (0x400, 0x500),
            (0x501, 0x501),
        ];
        let olds: [&[(u32, u32)]; 5] = [
            &[],
            &[(0x80, 0x90)],
            &[(0x600, 0x700)],
            &[(0x110, 0x121), (0x131, 0x3ff), (0x1_0000, 0x10_ffff)],
            &[(0x80, 0x10_ffff)],
        ];
        for old in olds {
            let mut one = Class::default();
            let mut each = Class::default();
            for &(a, b) in old {
                one.add_range(a, b);
                each.add_range(a, b);
            }
            one.add_sorted_ranges(&new);
            for &(a, b) in &new {
                each.add_range(a, b);
            }
            assert_eq!(one.ranges, each.ranges, "over {old:?}");
        }
    }

    /// Ranges added in any order, overlapping, adjacent or apart, end as
    /// the sorted, merged ranges of the codes they cover.
    #[test]
    fn ranges_in_any_order_merge() {
        const N: u32 = 300;
        let mut seed: u32 = 0x9e37_79b9;
        let mut next = |m: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % m
        };
        for _ in 0..200 {
            let mut class = Class::default();
            let mut set = [false; N as usize];
            for _ in 0..next(40) {
                let a = next(N);
                let b = (a + next(6)).min(N - 1);
                // Either way round: `add_range` orders its ends.
                if next(2) == 0 {
                    class.add_range(a, b);
                } else {
                    class.add_range(b, a);
                }
                set[a as usize..=b as usize]
                    .iter_mut()
                    .for_each(|s| *s = true);
            }
            let mut want: Vec<(u32, u32)> = Vec::new();
            for i in (0..N).filter(|&i| set[i as usize]) {
                match want.last_mut() {
                    Some(last) if last.1 + 1 == i => last.1 = i,
                    _ => want.push((i, i)),
                }
            }
            assert_eq!(class.ranges, want);
        }
    }
}
