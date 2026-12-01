// SPDX-FileCopyrightText: 2002-2024 K.Kosako
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: BSD-2-Clause AND (GPL-3.0-or-later OR MIT)

//! Running a [`Program`]: Oniguruma's backtracking matcher (`match_at`
//! and `onig_search` in `src/regexec.c`), its stack discipline kept: what
//! is undone on backtracking, what an atomic group voids, where an empty
//! iteration leaves a loop, and how the longest match is chosen.

use crate::ast::{Anchor, Class};
use crate::compile::{Op, Program};
use crate::enc;
use crate::error::{Error, ErrorKind as E};
use crate::opt::{self, Find};
use crate::tables::Egcb;
use crate::unicode;

/// `DEFAULT_RETRY_LIMIT_IN_MATCH`: backtracks allowed from one start.
pub const RETRY_LIMIT_IN_MATCH: u64 = 10_000_000;

/// The search options jq passes (`ONIG_OPTION_FIND_*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    /// `ONIG_OPTION_FIND_LONGEST`: the longest match of all starts.
    pub longest: bool,
    /// `ONIG_OPTION_FIND_NOT_EMPTY`: an empty match does not count.
    pub not_empty: bool,
    /// `retry_limit_in_match`: the backtracks one start may take; `0`, as
    /// in Oniguruma, for no limit.
    pub retry_limit: u64,
}

/// Where a match and each group lie, as byte ranges of the text; a group
/// that did not take part is `None`.
pub type Region = Vec<Option<(usize, usize)>>;

/// An entry of the backtracking stack (`StackType`).
#[derive(Clone, Copy, Debug)]
enum Entry {
    Alt {
        pc: usize,
        pos: usize,
    },
    /// An entry an atomic group has cut (`STK_VOID`).
    Void,
    /// A capture's previous bounds, restored when popped; `end_op` for
    /// `OP_MEM_END_PUSH` (else `OP_MEM_START_PUSH`), `at` the position it
    /// set.
    Mem {
        n: usize,
        start: Option<usize>,
        end: Option<usize>,
        end_op: bool,
        at: usize,
    },
    EmptyCheckStart {
        id: usize,
        pos: usize,
    },
    /// A repeat counter's previous value.
    Count {
        id: usize,
        prev: u32,
    },
    Mark {
        id: usize,
        pos: usize,
    },
    Keep {
        pos: usize,
    },
}

/// Kept for the [`crate::Searcher`] API; Oniguruma's search finds what a
/// match must contain afresh from each start, as it does.
#[derive(Debug, Default)]
pub struct Hints;

/// Searches `text` from `start` to its end (`search_in_range`, as jq calls
/// `onig_search`: the whole text, the range to its end). The starts tried
/// are Oniguruma's, from what its optimizer found ([`opt::Info`]): each
/// start's backtracks count against the retry limit from zero, so a start
/// tried or skipped decides where `retry-limit-in-match over` comes.
#[expect(
    clippy::too_many_lines,
    reason = "Oniguruma's one search function; kept whole to stay comparable"
)]
pub fn search(
    prog: &Program,
    groups: usize,
    text: &[u8],
    start: usize,
    opts: SearchOptions,
    _hints: &mut Hints,
) -> Result<Option<Region>, Error> {
    let end = text.len();
    if start > end {
        return Ok(None);
    }
    let info = &prog.info;
    let mut m = Matcher {
        prog,
        text,
        search_start: start,
        opts,
        groups,
        best_len: None,
        best_region: None,
    };
    // `MATCH_AND_RETURN_CHECK`: a longest search records its best and
    // goes on.
    macro_rules! try_at {
        ($s:expr) => {
            if let Some(region) = m.match_at($s)? {
                return Ok(Some(region));
            }
        };
    }
    let newline = |p: usize| p < end && text[p] == b'\n';
    if end == 0 {
        // The empty string.
        if info.threshold_len == 0 {
            try_at!(0);
        }
        return Ok(m.best_region);
    }
    let mut start = start;
    let mut range = end;
    // Anchors narrow the starts (`/* anchor optimize */`).
    if info.anchor != 0 {
        let mut semi: Option<(usize, usize)> = None;
        if info.anchor & opt::BEGIN_POSITION != 0 {
            range = if range > start { start + 1 } else { start };
        } else if info.anchor & opt::BEGIN_BUF != 0 {
            if range > start {
                if start != 0 {
                    return Ok(None);
                }
                range = 1;
            } else {
                return Ok(None);
            }
        } else if info.anchor & opt::END_BUF != 0 {
            semi = Some((end, end));
        } else if info.anchor & opt::SEMI_END_BUF != 0 {
            let pre_end = enc::prev(text, 0, end);
            match pre_end {
                Some(pe) if newline(pe) => {
                    if pe > 0 && start <= pe {
                        semi = Some((pe, end));
                    }
                }
                _ => semi = Some((end, end)),
            }
        } else if info.anchor & opt::ANYCHAR_INF_ML != 0 && range > start {
            range = start + 1;
        }
        // `end_buf:`.
        if let Some((min_semi, max_semi)) = semi {
            if dist(max_semi, 0) < u64::from(info.anc_dist_min) {
                return Ok(None);
            }
            let dmin = u64::from(info.anc_dist_min);
            if range > start {
                if info.anc_dist_max != opt::INFINITE
                    && dist(min_semi, start) > u64::from(info.anc_dist_max)
                {
                    start = min_semi - info.anc_dist_max as usize;
                    if start < end {
                        start = right_adjust(text, 0, start);
                    }
                }
                if dist(max_semi, range - 1) < dmin {
                    if dist(max_semi + 1, 0) < dmin {
                        return Ok(None);
                    }
                    range = max_semi + 1 - info.anc_dist_min as usize;
                }
                if start > range {
                    return Ok(None);
                }
            } else {
                if info.anc_dist_max != opt::INFINITE
                    && dist(min_semi, range) > u64::from(info.anc_dist_max)
                {
                    range = min_semi - info.anc_dist_max as usize;
                }
                if dist(max_semi, start) < dmin {
                    if dist(max_semi, 0) < dmin {
                        return Ok(None);
                    }
                    start = enc::left_adjust(text, 0, max_semi - info.anc_dist_min as usize);
                }
                if range > start {
                    return Ok(None);
                }
            }
        }
    }
    let mut s = start;
    if range > start {
        if info.find != Find::None {
            let sch_range = match info.dist_max {
                0 => range,
                opt::INFINITE => end,
                d if dist(end, range) < u64::from(d) => end,
                d => range + d as usize,
            };
            if dist(end, start) < u64::from(info.threshold_len) {
                return Ok(m.best_region);
            }
            if info.dist_max != opt::INFINITE {
                loop {
                    let Some((low, high)) = forward_search(text, info, s, sch_range) else {
                        return Ok(m.best_region);
                    };
                    s = s.max(low);
                    while s <= high {
                        try_at!(s);
                        s += enc::len(text, s);
                    }
                    if s >= range {
                        return Ok(m.best_region);
                    }
                }
            }
            // Check only.
            if forward_search(text, info, s, sch_range).is_none() {
                return Ok(m.best_region);
            }
            if info.anchor & opt::ANYCHAR_INF != 0
                && info.anchor & (opt::LOOK_BEHIND | opt::PREC_READ_NOT) == 0
            {
                // A failed `.*` at the head fails at every start up to
                // the next newline.
                while s < range {
                    try_at!(s);
                    let mut prev = s;
                    s += enc::len(text, s);
                    while !newline(prev) && s < range {
                        prev = s;
                        s += enc::len(text, s);
                    }
                }
                return Ok(m.best_region);
            }
        }
        loop {
            try_at!(s);
            if s >= range {
                break;
            }
            s += enc::len(text, s);
        }
    } else {
        // A search at the end (`range == start`) goes backward: with a
        // string to find, the text left is shorter than any match.
        if info.find != Find::None {
            return Ok(m.best_region);
        }
        try_at!(s);
    }
    Ok(m.best_region)
}

/// `DIST_CAST(a - b)`: the distance, any negative one as large as can be.
fn dist(a: usize, b: usize) -> u64 {
    a.checked_sub(b)
        .and_then(|d| u64::try_from(d).ok())
        .unwrap_or(u64::MAX)
}

/// The start of the character at or after `at`
/// (`onigenc_get_right_adjust_char_head`).
fn right_adjust(text: &[u8], base: usize, at: usize) -> usize {
    let p = enc::left_adjust(text, base, at);
    if p < at { p + enc::len(text, p) } else { p }
}

/// `forward_search`: from `start`, where a match may begin given the next
/// place the string or a byte of the map is, as `(low, high)`.
fn forward_search(
    text: &[u8],
    info: &opt::Info,
    start: usize,
    range: usize,
) -> Option<(usize, usize)> {
    let end = text.len();
    let mut p = start;
    let dist_min = info.dist_min as usize;
    if info.dist_min != 0 {
        if dist(end, p) <= u64::from(info.dist_min) {
            return None;
        }
        let q = p + dist_min;
        while p < q {
            p += enc::len(text, p);
        }
    }
    let mut pprev: Option<usize> = None;
    loop {
        let found = match &info.find {
            Find::Exact(e) => exact_search(text, e, p, range),
            Find::Map(map) => map_search(text, map, p, range),
            Find::None => None,
        };
        p = found.filter(|&f| f < range)?;
        let gate = if dist(p, start) < u64::from(info.dist_min) {
            true
        } else if info.sub_anchor == opt::BEGIN_LINE {
            p != 0
                && enc::prev(text, pprev.unwrap_or(0), p)
                    .is_some_and(|prev| !(prev < end && text[prev] == b'\n'))
        } else if info.sub_anchor == opt::END_LINE {
            p != end && text[p] != b'\n'
        } else {
            false
        };
        if gate {
            pprev = Some(p);
            p += enc::len(text, p);
            continue;
        }
        if info.dist_max == 0 {
            return Some((p, p));
        }
        let mut low = 0;
        if info.dist_max != opt::INFINITE && dist(p, 0) >= u64::from(info.dist_max) {
            low = p - info.dist_max as usize;
            if low > start {
                low = right_adjust(text, start, low);
            }
        }
        let high = p.saturating_sub(dist_min);
        return Some((low, high));
    }
}

/// The first place at or after `from` the string starts, starting at
/// `range` at the latest (`sunday_quick_search`).
fn exact_search(text: &[u8], e: &[u8], from: usize, range: usize) -> Option<usize> {
    let last = text.len().checked_sub(e.len())?.min(range);
    (from..=last).find(|&i| text[i..i + e.len()] == *e)
}

/// The first character at or after `from`, before `range`, whose first
/// byte is in the map (`map_search`).
fn map_search(text: &[u8], map: &[bool; 256], from: usize, range: usize) -> Option<usize> {
    let mut s = from;
    while s < range {
        if map[usize::from(text[s])] {
            return Some(s);
        }
        s += enc::len(text, s);
    }
    None
}

struct Matcher<'p, 't> {
    prog: &'p Program,
    text: &'t [u8],
    /// `msa->start`, where `\G` matches.
    search_start: usize,
    opts: SearchOptions,
    groups: usize,
    /// For the longest search: the best length over all starts so far
    /// (`msa->best_len`) and its region.
    best_len: Option<usize>,
    best_region: Option<Region>,
}

impl Matcher<'_, '_> {
    /// `match_at`: a match starting at `sstart`, or `None`.
    #[expect(
        clippy::too_many_lines,
        reason = "Oniguruma's one dispatch loop over the instructions; kept whole to stay comparable"
    )]
    fn match_at(&mut self, sstart: usize) -> Result<Option<Region>, Error> {
        let text = self.text;
        let end = text.len();
        let ops = &self.prog.ops;
        let mut stack: Vec<Entry> = Vec::new();
        let mut mbeg: Vec<Option<usize>> = vec![None; self.groups + 1];
        let mut mend: Vec<Option<usize>> = vec![None; self.groups + 1];
        let mut counts: Vec<u32> = vec![0; self.prog.repeats.len()];
        let mut keep = sstart;
        let mut local_best: Option<usize> = None;
        let mut retries: u64 = 0;
        let mut pc = 0;
        let mut s = sstart;
        // `fail:`: pop to the next alternative, undoing on the way.
        macro_rules! fail {
            () => {{
                loop {
                    // `CHECK_RETRY_LIMIT_IN_MATCH` after each `STACK_POP`,
                    // the bottom entry's (`FinishCode`) included.
                    let popped = stack.pop();
                    if matches!(popped, None | Some(Entry::Alt { .. })) {
                        retries += 1;
                        let limit = self.opts.retry_limit;
                        if limit != 0 && retries >= limit {
                            return Err(Error::new(E::RetryLimitInMatchOver));
                        }
                    }
                    match popped {
                        None => return Ok(None),
                        Some(Entry::Alt { pc: p, pos }) => {
                            pc = p;
                            s = pos;
                            break;
                        }
                        Some(Entry::Mem {
                            n,
                            start: a,
                            end: b,
                            ..
                        }) => {
                            mbeg[n] = a;
                            mend[n] = b;
                        }
                        Some(Entry::Count { id, prev }) => counts[id] = prev,
                        Some(_) => {}
                    }
                }
                continue;
            }};
        }
        loop {
            match &ops[pc] {
                Op::End => {
                    let n = s - sstart;
                    if n == 0 && self.opts.not_empty {
                        fail!();
                    }
                    if self.opts.longest {
                        // A match counts only if no start so far has a
                        // longer one; either way, look on for longer. (The
                        // early stop for a match reaching the end needs
                        // the best to be this start's, which it then
                        // cannot exceed.)
                        if local_best.is_none_or(|b| n > b) && self.best_len.is_none_or(|b| n > b) {
                            local_best = Some(n);
                            self.best_len = Some(n);
                            let k = keep_of(&stack, keep).min(s);
                            self.best_region = Some(region(k, s, &mbeg, &mend));
                        }
                        fail!();
                    }
                    let k = keep.min(s);
                    return Ok(Some(region(k, s, &mbeg, &mend)));
                }
                Op::Str(b) => {
                    if end - s < b.len() || text[s..s + b.len()] != **b {
                        fail!();
                    }
                    s += b.len();
                }
                Op::Class(cc) => {
                    let Some(n) = class_step(cc, text, s) else {
                        fail!();
                    };
                    s = n;
                }
                Op::Any { multiline } => {
                    if s >= end {
                        fail!();
                    }
                    let n = enc::len(text, s);
                    if n < lead_len(text[s]) {
                        // `DATA_ENSURE(n)` on a character cut short.
                        fail!();
                    }
                    if !multiline && text[s] == b'\n' {
                        fail!();
                    }
                    s += n;
                }
                Op::Word { not } => {
                    if s >= end || unicode::is_word(enc::code(text, s)) == *not {
                        fail!();
                    }
                    s += enc::len(text, s);
                }
                Op::Anchor(a) => {
                    if !self.anchor(*a, s) {
                        fail!();
                    }
                }
                Op::Push(t) => stack.push(Entry::Alt { pc: *t, pos: s }),
                Op::PushOrJumpExact1 { to, c } => {
                    if s < end && text[s] == *c {
                        stack.push(Entry::Alt { pc: *to, pos: s });
                    } else {
                        pc = *to;
                        continue;
                    }
                }
                Op::PushIfPeekNext { to, c } => {
                    if s < end && text[s] == *c {
                        stack.push(Entry::Alt { pc: *to, pos: s });
                    }
                }
                Op::AnyStar { multiline, peek } => {
                    // The way on is pushed before each character, and
                    // not at the end; a newline fails into the push made
                    // before it.
                    // (`fail!` continues the innermost loop, so the loop
                    // only says whether to fail.)
                    let mut failed = false;
                    while s < end {
                        if peek.is_none_or(|c| text[s] == c) {
                            stack.push(Entry::Alt { pc: pc + 1, pos: s });
                        }
                        let n = lead_len(text[s]);
                        if (n > 1 || !*multiline) && end - s < n || !*multiline && text[s] == b'\n'
                        {
                            failed = true;
                            break;
                        }
                        s += n;
                    }
                    if failed {
                        fail!();
                    }
                }
                Op::Jump(t) => {
                    pc = *t;
                    continue;
                }
                Op::Pop => {
                    stack.pop();
                }
                Op::Fail => fail!(),
                Op::MemStart(n) => {
                    stack.push(Entry::Mem {
                        n: *n,
                        start: mbeg[*n],
                        end: mend[*n],
                        end_op: false,
                        at: s,
                    });
                    mbeg[*n] = Some(s);
                    mend[*n] = None;
                }
                Op::MemEnd(n) => {
                    stack.push(Entry::Mem {
                        n: *n,
                        start: mbeg[*n],
                        end: mend[*n],
                        end_op: true,
                        at: s,
                    });
                    mend[*n] = Some(s);
                }
                Op::EmptyCheckStart(id) => stack.push(Entry::EmptyCheckStart { id: *id, pos: s }),
                Op::EmptyCheckEnd { id, memst } => {
                    let low = stack.iter().rposition(
                        |e| matches!(e, Entry::EmptyCheckStart { id: i, .. } if i == id),
                    );
                    let at = low.map(|k| match stack[k] {
                        Entry::EmptyCheckStart { pos, .. } => pos,
                        _ => usize::MAX,
                    });
                    if at == Some(s) && low.is_none_or(|k| empty_mem(&stack, k, *memst)) {
                        // An empty iteration: skip the loop's next step.
                        pc += 2;
                        continue;
                    }
                }
                Op::Repeat { id, greedy, after } => {
                    stack.push(Entry::Count {
                        id: *id,
                        prev: counts[*id],
                    });
                    counts[*id] = 0;
                    if self.prog.repeats[*id].0 == 0 {
                        if *greedy {
                            stack.push(Entry::Alt { pc: *after, pos: s });
                        } else {
                            stack.push(Entry::Alt { pc: pc + 1, pos: s });
                            pc = *after;
                            continue;
                        }
                    }
                }
                Op::RepeatInc { id, greedy, body } => {
                    stack.push(Entry::Count {
                        id: *id,
                        prev: counts[*id],
                    });
                    counts[*id] += 1;
                    let c = counts[*id];
                    let (lower, upper) = self.prog.repeats[*id];
                    if upper.is_some_and(|u| c >= u) {
                        // Done: go on after the loop.
                    } else if c >= lower {
                        if *greedy {
                            stack.push(Entry::Alt { pc: pc + 1, pos: s });
                            pc = *body;
                            continue;
                        }
                        stack.push(Entry::Alt { pc: *body, pos: s });
                    } else {
                        pc = *body;
                        continue;
                    }
                }
                Op::Mark(id) => stack.push(Entry::Mark { id: *id, pos: s }),
                Op::CutToMark { id, restore_pos } => {
                    // `STACK_TO_VOID_TO_MARK`: alternatives, empty-check
                    // starts and this mark are voided; captures, counters
                    // and saved values stay to be undone later.
                    for e in stack.iter_mut().rev() {
                        match *e {
                            Entry::Mark { id: i, pos } if i == *id => {
                                *e = Entry::Void;
                                if *restore_pos {
                                    s = pos;
                                }
                                break;
                            }
                            Entry::Alt { .. } | Entry::EmptyCheckStart { .. } => *e = Entry::Void,
                            _ => {}
                        }
                    }
                }
                Op::PopToMark(id) => {
                    // `STACK_POP_TIL_MARK`, undoing on the way.
                    while let Some(e) = stack.pop() {
                        match e {
                            Entry::Mark { id: i, .. } if i == *id => break,
                            Entry::Mem {
                                n,
                                start: a,
                                end: b,
                                ..
                            } => {
                                mbeg[n] = a;
                                mend[n] = b;
                            }
                            Entry::Count { id, prev } => counts[id] = prev,
                            _ => {}
                        }
                    }
                }
                Op::StepBack(n) => {
                    let Some(p) = step_back(text, s, *n) else {
                        fail!();
                    };
                    s = p;
                }
                Op::Backref { groups, icase } => {
                    // `OP_BACKREF_N` for one group, `OP_BACKREF_MULTI` for
                    // several: the first group set that matches, with no
                    // going back to the others.
                    let mut ok = None;
                    for &g in groups {
                        let (Some(a), Some(b)) = (mbeg[g], mend[g]) else {
                            continue;
                        };
                        let n = b - a;
                        if n == 0 {
                            ok = Some(s);
                            break;
                        }
                        if end - s < n {
                            continue;
                        }
                        let got = if *icase {
                            cmp_ic(&text[a..b], text, s, s + n)
                        } else {
                            (text[a..b] == text[s..s + n]).then_some(s + n)
                        };
                        if got.is_some() {
                            ok = got;
                            break;
                        }
                    }
                    let Some(p) = ok else {
                        fail!();
                    };
                    s = p;
                }
                Op::BackrefCheck(groups) => {
                    if !groups
                        .iter()
                        .any(|&g| mbeg[g].is_some() && mend[g].is_some())
                    {
                        fail!();
                    }
                }
                Op::SaveKeep => stack.push(Entry::Keep { pos: s }),
                Op::UpdateKeep => keep = keep_of(&stack, keep),
            }
            pc += 1;
        }
    }
}

/// `STACK_EMPTY_CHECK_MEM` (`USE_RIGID_CHECK_CAPTURES_IN_EMPTY_REPEAT`):
/// whether an iteration that matched nothing is empty all the same, the
/// groups of `memst` (bits 1 to 31) captured in it having captured what
/// they held before, or nothing both times. `memst` 0 is the plain check.
fn empty_mem(stack: &[Entry], low: usize, memst: u32) -> bool {
    let mut ms = memst;
    if ms == 0 {
        return true;
    }
    let bit = |z: usize| if z < 32 { 1u32 << z } else { 0 };
    for k in (low + 1..stack.len()).rev() {
        let Entry::Mem {
            n: z,
            start: s1,
            end_op: true,
            at: e1,
            ..
        } = stack[k]
        else {
            continue;
        };
        if ms & bit(z) == 0 {
            continue;
        }
        let first_start = stack[low..k].iter().find_map(|e| match *e {
            Entry::Mem {
                n,
                start,
                end,
                end_op: false,
                ..
            } if n == z => Some((start, end)),
            _ => None,
        });
        if let Some((s0, e0)) = first_start {
            let Some(e0) = e0 else {
                return false;
            };
            let s1 = s1.unwrap_or(usize::MAX);
            let s0 = s0.unwrap_or(usize::MAX);
            if (e0 != e1 || s0 != s1) && (s1 != e1 || s0 != e0) {
                return false;
            }
            ms &= !bit(z);
        }
        if ms == 0 {
            break;
        }
    }
    true
}

/// `STACK_GET_SAVE_VAL_TYPE_LAST(SAVE_KEEP)`: the last `\K` on the stack,
/// or `keep` as it was.
fn keep_of(stack: &[Entry], keep: usize) -> usize {
    stack
        .iter()
        .rev()
        .find_map(|e| match e {
            Entry::Keep { pos } => Some(*pos),
            _ => None,
        })
        .unwrap_or(keep)
}

/// The region of a match from `from` to `to`, its groups as the capture
/// arrays hold them.
fn region(from: usize, to: usize, mbeg: &[Option<usize>], mend: &[Option<usize>]) -> Region {
    let mut r = vec![Some((from, to))];
    for g in 1..mbeg.len() {
        r.push(match (mbeg[g], mend[g]) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        });
    }
    r
}

impl Matcher<'_, '_> {
    fn anchor(&self, a: Anchor, s: usize) -> bool {
        let text = self.text;
        let end = text.len();
        let newline_at = |p: usize| p < end && text[p] == b'\n';
        match a {
            Anchor::BeginBuf => s == 0,
            Anchor::EndBuf => s == end,
            Anchor::BeginPosition => s == self.search_start,
            Anchor::BeginLine => {
                s == 0 || (s < end && enc::prev(text, 0, s).is_some_and(newline_at))
            }
            Anchor::EndLine => s == end || newline_at(s),
            Anchor::SemiEndBuf => s == end || (newline_at(s) && s + 1 == end),
            Anchor::WordBoundary | Anchor::NoWordBoundary => {
                let word_at = |p: usize| unicode::is_word(enc::code(text, p));
                let boundary = if s == 0 {
                    if a == Anchor::NoWordBoundary {
                        return !(s < end && word_at(s));
                    }
                    s < end && word_at(s)
                } else {
                    let prev = enc::prev(text, 0, s).expect("not at the start");
                    if s == end {
                        word_at(prev)
                    } else {
                        word_at(s) != word_at(prev)
                    }
                };
                boundary == (a == Anchor::WordBoundary)
            }
            Anchor::TextSegmentBoundary => egcb_break(text, s),
            Anchor::NoTextSegmentBoundary => !egcb_break(text, s),
        }
    }
}

/// The length of the character a lead byte starts, uncut.
fn lead_len(b: u8) -> usize {
    enc::len(&[b, 0x80, 0x80, 0x80], 0)
}

/// `onigenc_step_back`: `n` characters back from `s`.
fn step_back(text: &[u8], mut s: usize, n: u32) -> Option<usize> {
    for _ in 0..n {
        s = enc::prev(text, 0, s)?;
    }
    Some(s)
}

/// A class instruction at `s` (`OP_CCLASS*`): where the match goes on.
fn class_step(cc: &Class, text: &[u8], s: usize) -> Option<usize> {
    let end = text.len();
    if s >= end {
        return None;
    }
    let mb = lead_len(text[s]) != 1;
    let bit = cc.bit(u32::from(text[s]));
    let in_ranges = |s: usize| -> Option<bool> {
        let n = lead_len(text[s]);
        if end - s < n {
            return None;
        }
        Some(unicode::in_ranges(&cc.ranges, enc::code(text, s)))
    };
    // A multibyte character not in a negated class's ranges, or cut short.
    let mb_not = |s: usize| match in_ranges(s) {
        None => Some(end),
        Some(true) => None,
        Some(false) => Some(s + lead_len(text[s])),
    };
    match (cc.ranges.is_empty(), cc.bits == [0; 4], cc.not) {
        // `OP_CCLASS`
        (true, _, false) => (bit && !mb).then_some(s + 1),
        // `OP_CCLASS_NOT`
        (true, _, true) => (!bit).then(|| (s + lead_len(text[s])).min(end)),
        // `OP_CCLASS_MB`
        (false, true, false) => {
            if mb {
                in_ranges(s)?.then_some(s + lead_len(text[s]))
            } else {
                None
            }
        }
        // `OP_CCLASS_MB_NOT`
        (false, true, true) => {
            if mb {
                mb_not(s)
            } else {
                Some(s + 1)
            }
        }
        // `OP_CCLASS_MIX`
        (false, false, false) => {
            if mb {
                in_ranges(s)?.then_some(s + lead_len(text[s]))
            } else {
                bit.then_some(s + 1)
            }
        }
        // `OP_CCLASS_MIX_NOT`
        (false, false, true) => {
            if mb {
                mb_not(s)
            } else {
                (!bit).then_some(s + 1)
            }
        }
    }
}

/// `string_cmp_ic`: the captured bytes against the text from `s`, one
/// character's fold against the other's; the text read no further than
/// `limit`.
fn cmp_ic(cap: &[u8], text: &[u8], mut s: usize, limit: usize) -> Option<usize> {
    let mut p = 0;
    while p < cap.len() {
        let f1 = unicode::fold(enc::code(cap, p));
        p += enc::len(cap, p);
        if s >= limit {
            return None;
        }
        let f2 = unicode::fold(enc::code(&text[..limit], s));
        s += enc::len(&text[..limit], s);
        if f1 != f2 {
            return None;
        }
        if s >= limit && p < cap.len() {
            return None;
        }
    }
    Some(s)
}

/// `onigenc_egcb_is_break_position`.
fn egcb_break(text: &[u8], p: usize) -> bool {
    let end = text.len();
    if p == 0 || p == end {
        return true;
    }
    let Some(mut prev) = enc::prev(text, 0, p) else {
        return true;
    };
    let from = enc::code(text, prev);
    let to = enc::code(text, p);
    match egcb_2code(from, to) {
        Break::Not => false,
        Break::Yes => true,
        Break::UndefGb11 => {
            let pict = extended_pictographic();
            while let Some(q) = enc::prev(text, 0, prev) {
                prev = q;
                let c = enc::code(text, q);
                if unicode::is_ctype(c, pict) {
                    return false;
                }
                if unicode::egcb(c) != Some(Egcb::Extend) {
                    break;
                }
            }
            true
        }
        Break::UndefRiRi => {
            let mut n = 0;
            while let Some(q) = enc::prev(text, 0, prev) {
                prev = q;
                if unicode::egcb(enc::code(text, q)) != Some(Egcb::RegionalIndicator) {
                    break;
                }
                n += 1;
            }
            n % 2 != 0
        }
    }
}

fn extended_pictographic() -> usize {
    unicode::property(b"ExtendedPictographic").expect("a property Oniguruma has")
}

enum Break {
    Not,
    Yes,
    UndefGb11,
    UndefRiRi,
}

/// `unicode_egcb_is_break_2code`.
fn egcb_2code(from_c: u32, to_c: u32) -> Break {
    use Egcb as G;
    let from = unicode::egcb(from_c);
    let to = unicode::egcb(to_c);
    if from.is_none() && to.is_none() {
        return Break::Yes;
    }
    if from == Some(G::CR) && to == Some(G::LF) {
        return Break::Not;
    }
    let control = |t: Option<G>| matches!(t, Some(G::Control | G::CR | G::LF));
    if control(from) || control(to) {
        return Break::Yes;
    }
    let hangul = |t: Option<G>| matches!(t, Some(G::L | G::LV | G::LVT | G::T | G::V));
    if hangul(from) && hangul(to) {
        if from == Some(G::L) && to != Some(G::T) {
            return Break::Not;
        }
        if matches!(from, Some(G::LV | G::V)) && matches!(to, Some(G::V | G::T)) {
            return Break::Not;
        }
        if to == Some(G::T) && matches!(from, Some(G::LVT | G::T)) {
            return Break::Not;
        }
        return Break::Yes;
    }
    if matches!(to, Some(G::Extend | G::ZWJ | G::SpacingMark)) || from == Some(G::Prepend) {
        return Break::Not;
    }
    if from == Some(G::ZWJ) {
        if unicode::is_ctype(to_c, extended_pictographic()) {
            return Break::UndefGb11;
        }
        return Break::Yes;
    }
    if from == Some(G::RegionalIndicator) && to == Some(G::RegionalIndicator) {
        return Break::UndefRiRi;
    }
    Break::Yes
}
