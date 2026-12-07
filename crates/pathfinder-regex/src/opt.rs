// SPDX-FileCopyrightText: 2002-2024 K.Kosako
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: BSD-2-Clause AND (GPL-3.0-or-later OR MIT)

//! What a search looks for before it matches, and where a match may start
//! (`set_optimize_info_from_tree` and what it calls, in `src/regcomp.c`).
//!
//! It decides at which starts [`crate::exec`] runs the matcher, and each
//! start's backtracks are counted from zero against the retry limit: the
//! starts Oniguruma skips are the starts jq's `retry-limit-in-match` never
//! sees. So this is Oniguruma's optimizer as it is, its choice between an
//! exact string and a map of first bytes included, measured by
//! `tools/regex-retry-diff.py`.

use std::cell::RefCell;

use crate::ast::{Anchor, Class, Node};
use crate::enc;

/// `INFINITE_LEN` (`OnigLen` is C's `unsigned int`).
pub const INFINITE: u32 = u32::MAX;

/// `OPT_EXACT_MAXLEN`: the longest string the optimizer keeps.
const OPT_EXACT_MAXLEN: usize = 24;

// `ANCR_*`, the bits the optimizer keeps.
pub const PREC_READ: u32 = 1 << 0;
pub const PREC_READ_NOT: u32 = 1 << 1;
pub const LOOK_BEHIND: u32 = 1 << 2;
pub const BEGIN_BUF: u32 = 1 << 4;
pub const BEGIN_LINE: u32 = 1 << 5;
pub const BEGIN_POSITION: u32 = 1 << 6;
pub const END_BUF: u32 = 1 << 7;
pub const SEMI_END_BUF: u32 = 1 << 8;
pub const END_LINE: u32 = 1 << 9;
pub const ANYCHAR_INF: u32 = 1 << 14;
pub const ANYCHAR_INF_ML: u32 = 1 << 15;

/// `distance_add`.
pub const fn distance_add(a: u32, b: u32) -> u32 {
    if a == INFINITE || b == INFINITE || a > INFINITE - b {
        INFINITE
    } else {
        a + b
    }
}

/// `distance_multiply`.
pub const fn distance_multiply(d: u32, m: u32) -> u32 {
    if m == 0 {
        0
    } else if d < INFINITE / m {
        d * m
    } else {
        INFINITE
    }
}

/// How the search finds where a match may be (`reg->optimize`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Find {
    /// `OPTIMIZE_NONE`: every start.
    None,
    /// `OPTIMIZE_STR_FAST`: an exact string.
    Exact(Box<[u8]>),
    /// `OPTIMIZE_MAP`: a set of first bytes.
    Map(ByteSet),
}

/// A set of bytes (`UChar map[CHAR_MAP_SIZE]`), as bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ByteSet([u64; 4]);

impl ByteSet {
    /// Whether `b` is in the set.
    pub const fn has(&self, b: u8) -> bool {
        self.0[(b >> 6) as usize] & (1 << (b & 63)) != 0
    }

    fn insert(&mut self, b: u8) {
        self.0[usize::from(b >> 6)] |= 1 << (b & 63);
    }

    /// The bytes in the set, in order.
    fn bytes(self) -> impl Iterator<Item = u8> {
        (0..=255u8).filter(move |&b| self.has(b))
    }
}

/// The string the optimizer keeps, at most `OPT_EXACT_MAXLEN` bytes, held
/// inline so that copying a node's information allocates nothing.
#[derive(Clone, Copy, Debug, Default)]
struct Exact {
    len: u8,
    buf: [u8; OPT_EXACT_MAXLEN],
}

impl std::ops::Deref for Exact {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.buf[..usize::from(self.len)]
    }
}

impl Exact {
    /// Appends `b`; the caller keeps the total within `OPT_EXACT_MAXLEN`.
    fn extend_from_slice(&mut self, b: &[u8]) {
        let at = usize::from(self.len);
        self.buf[at..at + b.len()].copy_from_slice(b);
        self.len += u8::try_from(b.len()).unwrap_or(0);
    }

    fn truncate(&mut self, n: usize) {
        self.len = self.len.min(u8::try_from(n).unwrap_or(u8::MAX));
    }
}

/// The search side of a compiled pattern (the `regex_t` fields
/// `set_optimize_info_from_tree` sets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub find: Find,
    pub dist_min: u32,
    pub dist_max: u32,
    pub threshold_len: u32,
    pub anchor: u32,
    pub anc_dist_min: u32,
    pub anc_dist_max: u32,
    pub sub_anchor: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Mml {
    min: u32,
    max: u32,
}

impl Mml {
    const fn new(min: u32, max: u32) -> Self {
        Self { min, max }
    }

    /// `mml_add`.
    fn add(&mut self, o: Self) {
        self.min = distance_add(self.min, o.min);
        self.max = distance_add(self.max, o.max);
    }

    /// `mml_alt_merge`.
    fn alt_merge(&mut self, o: Self) {
        self.min = self.min.min(o.min);
        self.max = self.max.max(o.max);
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Anc {
    left: u32,
    right: u32,
}

/// `is_left`.
const fn is_left(a: u32) -> bool {
    !matches!(
        a,
        END_BUF | SEMI_END_BUF | END_LINE | PREC_READ | PREC_READ_NOT
    )
}

impl Anc {
    /// `concat_opt_anc_info`.
    fn concat(left: Self, right: Self, left_len: u32, right_len: u32) -> Self {
        let mut to = Self {
            left: left.left,
            right: right.right,
        };
        if left_len == 0 {
            to.left |= right.left;
        }
        if right_len == 0 {
            to.right |= left.right;
        } else {
            to.right |= left.right & PREC_READ_NOT;
        }
        to
    }

    /// `add_opt_anc_info`.
    fn add(&mut self, a: u32) {
        if is_left(a) {
            self.left |= a;
        } else {
            self.right |= a;
        }
    }

    /// `remove_opt_anc_info`.
    fn remove(&mut self, a: u32) {
        if is_left(a) {
            self.left &= !a;
        } else {
            self.right &= !a;
        }
    }

    /// `is_set_opt_anc_info`.
    const fn has(self, a: u32) -> bool {
        self.left & a != 0 || self.right & a != 0
    }

    /// `alt_merge_opt_anc_info`.
    fn alt_merge(&mut self, o: Self) {
        self.left &= o.left;
        self.right &= o.right;
    }
}

/// `OptStr`.
#[derive(Clone, Debug, Default)]
struct OptStr {
    mm: Mml,
    anc: Anc,
    reach_end: bool,
    s: Exact,
}

impl OptStr {
    fn clear(&mut self) {
        *self = Self::default();
    }

    fn is_full(&self) -> bool {
        self.s.len() >= OPT_EXACT_MAXLEN
    }

    /// `concat_opt_exact`: `true` when it filled up.
    fn concat(&mut self, add: &Self) -> bool {
        let mut full = false;
        let mut p = 0;
        while p < add.s.len() {
            let len = enc::len(&add.s, p);
            if self.s.len() + len > OPT_EXACT_MAXLEN {
                full = true;
                break;
            }
            self.s.extend_from_slice(&add.s[p..p + len]);
            p += len;
        }
        self.reach_end = if p == add.s.len() {
            add.reach_end
        } else {
            false
        };
        let mut tanc = Anc::concat(self.anc, add.anc, 1, 1);
        if !self.reach_end {
            tanc.right = 0;
        }
        self.anc = tanc;
        full
    }

    /// `concat_opt_exact_str`.
    fn concat_str(&mut self, s: &[u8]) {
        let mut p = 0;
        while p < s.len() && self.s.len() < OPT_EXACT_MAXLEN {
            let len = enc::len(s, p);
            if self.s.len() + len > OPT_EXACT_MAXLEN {
                break;
            }
            self.s.extend_from_slice(&s[p..p + len]);
            p += len;
        }
        if p >= s.len() {
            self.reach_end = true;
        }
    }

    /// `alt_merge_opt_exact`.
    fn alt_merge(&mut self, add: &Self) {
        if add.s.is_empty() || self.s.is_empty() || self.mm != add.mm {
            self.clear();
            return;
        }
        let mut i = 0;
        while i < self.s.len() && i < add.s.len() {
            if self.s[i] != add.s[i] {
                break;
            }
            let len = enc::len(&self.s, i);
            if (1..len).any(|j| self.s.get(i + j) != add.s.get(i + j)) {
                break;
            }
            i += len;
        }
        if !add.reach_end || i < add.s.len() || i < self.s.len() {
            self.reach_end = false;
        }
        self.s.truncate(i);
        self.anc.alt_merge(add.anc);
        if !self.reach_end {
            self.anc.right = 0;
        }
    }
}

/// `map_position_value`.
fn map_position_value(i: u8) -> i32 {
    const VALS: [i32; 128] = [
        5, 1, 1, 1, 1, 1, 1, 1, 1, 10, 10, 1, 1, 10, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
        1, 1, 1, 12, 4, 7, 4, 4, 4, 4, 4, 4, 5, 5, 5, 5, 5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 5,
        5, 5, 5, 5, 5, 5, 6, 6, 6, 6, 7, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6,
        6, 6, 5, 6, 5, 5, 5, 5, 6, 6, 6, 6, 7, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6,
        6, 6, 6, 6, 5, 5, 5, 5, 1,
    ];
    VALS.get(usize::from(i)).copied().unwrap_or(4)
}

/// `distance_value`.
fn distance_value(mm: Mml) -> i32 {
    const DIST_VALS: [i32; 100] = [
        1000, 500, 333, 250, 200, 167, 143, 125, 111, 100, 91, 83, 77, 71, 67, 63, 59, 56, 53, 50,
        48, 45, 43, 42, 40, 38, 37, 36, 34, 33, 32, 31, 30, 29, 29, 28, 27, 26, 26, 25, 24, 24, 23,
        23, 22, 22, 21, 21, 20, 20, 20, 19, 19, 19, 18, 18, 18, 17, 17, 17, 16, 16, 16, 16, 15, 15,
        15, 15, 14, 14, 14, 14, 14, 14, 13, 13, 13, 13, 13, 13, 12, 12, 12, 12, 12, 12, 11, 11, 11,
        11, 11, 11, 11, 11, 11, 10, 10, 10, 10, 10,
    ];
    if mm.max == INFINITE {
        return 0;
    }
    // `OnigLen` is unsigned: a position whose least is past its most (a
    // backreference to a group that cannot match has an infinite least
    // length) wraps, past the table, to 1.
    let d = mm.max.wrapping_sub(mm.min);
    usize::try_from(d)
        .ok()
        .and_then(|d| DIST_VALS.get(d))
        .copied()
        .unwrap_or(1)
}

/// `comp_distance_value`: positive when the second is the better.
fn comp_distance_value(d1: Mml, d2: Mml, v1: i32, v2: i32) -> i32 {
    if v2 <= 0 {
        return -1;
    }
    if v1 <= 0 {
        return 1;
    }
    let v1 = v1 * distance_value(d1);
    let v2 = v2 * distance_value(d2);
    if v2 > v1 {
        return 1;
    }
    if v2 < v1 {
        return -1;
    }
    match d2.min.cmp(&d1.min) {
        std::cmp::Ordering::Less => 1,
        std::cmp::Ordering::Greater => -1,
        std::cmp::Ordering::Equal => 0,
    }
}

/// `select_opt_exact`: keeps the better of `now` and `alt` in `now`.
fn select_opt_exact(now: &mut OptStr, alt: &OptStr) {
    let mut vn = i32::try_from(now.s.len()).unwrap_or(i32::MAX);
    let mut va = i32::try_from(alt.s.len()).unwrap_or(i32::MAX);
    if va == 0 {
        return;
    }
    if vn == 0 {
        *now = alt.clone();
        return;
    }
    if vn <= 2 && va <= 2 {
        va = map_position_value(now.s[0]);
        vn = map_position_value(alt.s[0]);
        if now.s.len() > 1 {
            vn += 5;
        }
        if alt.s.len() > 1 {
            va += 5;
        }
    }
    vn *= 2;
    va *= 2;
    if comp_distance_value(now.mm, alt.mm, vn, va) > 0 {
        *now = alt.clone();
    }
}

/// `OptMap`.
#[derive(Clone, Copy, Debug, Default)]
struct OptMap {
    mm: Mml,
    anc: Anc,
    value: i32,
    map: ByteSet,
}

impl OptMap {
    /// `add_char_opt_map`.
    fn add(&mut self, c: u8) {
        if !self.map.has(c) {
            self.map.insert(c);
            self.value += map_position_value(c);
        }
    }

    /// `select_opt_map`.
    fn select(&mut self, alt: &Self) {
        const Z: i32 = 1 << 15;
        if alt.value == 0 {
            return;
        }
        if self.value == 0 {
            *self = *alt;
            return;
        }
        let vn = Z / self.value;
        let va = Z / alt.value;
        if comp_distance_value(self.mm, alt.mm, vn, va) > 0 {
            *self = *alt;
        }
    }

    /// `alt_merge_opt_map`.
    fn alt_merge(&mut self, add: &Self) {
        if self.value == 0 {
            return;
        }
        if add.value == 0 || self.mm.max < add.mm.min {
            *self = Self::default();
            return;
        }
        self.mm.alt_merge(add.mm);
        for (w, a) in self.map.0.iter_mut().zip(add.map.0) {
            *w |= a;
        }
        self.value = self.map.bytes().map(map_position_value).sum();
        self.anc.alt_merge(add.anc);
    }
}

/// `comp_opt_exact_or_map`: positive when the map is the better.
fn comp_opt_exact_or_map(e: &OptStr, m: &OptMap) -> i32 {
    if m.value <= 0 {
        return -1;
    }
    let ae = 20 * i32::try_from(e.s.len()).unwrap_or(i32::MAX) * 3;
    let am = 20 * 5 * 2 / m.value;
    comp_distance_value(e.mm, m.mm, ae, am)
}

/// `OptNode`.
#[derive(Clone, Debug, Default)]
struct OptNode {
    len: Mml,
    anc: Anc,
    /// At the boundary.
    sb: OptStr,
    /// In the middle.
    sm: OptStr,
    /// In a lookahead.
    spr: OptStr,
    map: OptMap,
}

impl OptNode {
    /// `clear_node_opt_info` then `set_bound_node_opt_info`.
    fn bound(mm: Mml) -> Self {
        let mut o = Self::default();
        o.sb.mm = mm;
        o.spr.mm = mm;
        o.map.mm = mm;
        o
    }

    /// `concat_left_node_opt_info`.
    fn concat(&mut self, add: &mut Self) {
        self.anc = Anc::concat(self.anc, add.anc, self.len.max, add.len.max);
        if !add.sb.s.is_empty() && self.len.max == 0 {
            add.sb.anc = Anc::concat(self.anc, add.sb.anc, self.len.max, add.len.max);
        }
        if add.map.value > 0 && self.len.max == 0 && add.map.mm.max == 0 {
            add.map.anc.left |= self.anc.left;
        }
        let boundary_reached = self.sb.reach_end;
        let middle_reached = self.sm.reach_end;
        if add.len.max != 0 {
            self.sb.reach_end = false;
            self.sm.reach_end = false;
        }
        if !add.sb.s.is_empty() {
            if boundary_reached {
                self.sb.concat(&add.sb);
                add.sb.clear();
            } else if middle_reached {
                self.sm.concat(&add.sb);
                add.sb.clear();
            }
        }
        select_opt_exact(&mut self.sm, &add.sb);
        select_opt_exact(&mut self.sm, &add.sm);
        if !self.spr.s.is_empty() {
            if add.len.max > 0 {
                let spr = self.spr.clone();
                if self.spr.mm.max == 0 {
                    select_opt_exact(&mut self.sb, &spr);
                } else {
                    select_opt_exact(&mut self.sm, &spr);
                }
            }
        } else if !add.spr.s.is_empty() {
            self.spr = add.spr.clone();
        }
        self.map.select(&add.map);
        self.len.add(add.len);
    }

    /// `alt_merge_node_opt_info`.
    fn alt_merge(&mut self, add: &Self) {
        self.anc.alt_merge(add.anc);
        self.sb.alt_merge(&add.sb);
        self.sm.alt_merge(&add.sm);
        self.spr.alt_merge(&add.spr);
        self.map.alt_merge(&add.map);
        self.len.alt_merge(add.len);
    }
}

/// What the walk needs of the whole pattern.
pub struct Env<'a> {
    /// Each capture group's body, for a backreference's length.
    pub caps: &'a [Option<&'a Node>],
    /// The groups a backreference names, sorted, each once.
    pub backrefed: &'a [usize],
    /// Each group's lengths, once measured.
    pub lens: &'a Lens,
}

impl Env<'_> {
    /// Whether a backreference names group `num` (`backrefed_mem`).
    pub fn is_backrefed(&self, num: usize) -> bool {
        self.backrefed.binary_search(&num).is_ok()
    }
}

/// Each capture group's least and greatest length in bytes, kept from the
/// first time it is measured to the end of the compile, as Oniguruma keeps
/// them on the group's node (`en->min_len` under `ND_ST_FIXED_MIN`,
/// `en->max_len` under `ND_ST_FIXED_MAX`).
///
/// What is kept is what that first measure gave, a group then open
/// counted as nothing (`MARK1`: 0 at least, infinite at most), so a
/// length depends on which group was measured first: tuning's repeats,
/// then the optimizer's backreferences, then compiling, in that order.
/// Measured again each time, a pattern of 1 600 groups and 4 000
/// backreferences took a second to compile where jq takes 20 ms (T-092).
#[derive(Debug, Default)]
pub struct Lens {
    min: RefCell<Vec<Option<u32>>>,
    max: RefCell<Vec<Option<u32>>>,
}

/// Group `num`'s length through `len`, from `kept` once measured; `open_len`
/// while it is being measured (`MARK1`).
fn kept_len(
    num: usize,
    body: &Node,
    env: &Env<'_>,
    open: &mut Vec<usize>,
    len: fn(&Node, &Env<'_>, &mut Vec<usize>) -> u32,
    kept: &RefCell<Vec<Option<u32>>>,
    open_len: u32,
) -> u32 {
    if let Some(&Some(l)) = kept.borrow().get(num) {
        return l;
    }
    if open.contains(&num) {
        return open_len;
    }
    open.push(num);
    let l = len(body, env, open);
    open.pop();
    let mut kept = kept.borrow_mut();
    if kept.len() <= num {
        kept.resize(num + 1, None);
    }
    kept[num] = Some(l);
    l
}

/// `ONIGENC_MBC_MAXLEN_DIST` in UTF-8.
const MBC_MAXLEN: u32 = 4;

fn byte_len(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(INFINITE)
}

/// `node_min_byte_len`.
pub fn min_byte_len(n: &Node, env: &Env<'_>) -> u32 {
    min_len(n, env, &mut Vec::new())
}

fn min_len(n: &Node, env: &Env<'_>, open: &mut Vec<usize>) -> u32 {
    match n {
        Node::Backref {
            groups, recursive, ..
        } => {
            if *recursive {
                return 0;
            }
            groups
                .iter()
                .map(|&g| group_len(g, env, open, min_len, &env.lens.min, 0))
                .min()
                .unwrap_or(0)
        }
        Node::List(xs) => xs
            .iter()
            .fold(0, |acc, x| distance_add(acc, min_len(x, env, open))),
        Node::Alt(xs) => xs.iter().map(|x| min_len(x, env, open)).min().unwrap_or(0),
        Node::Str { bytes, .. } => byte_len(bytes.len()),
        Node::Class(_) | Node::Word { .. } | Node::Any { .. } => 1,
        Node::Quant { body, lower, .. } => {
            if *lower > 0 {
                distance_multiply(min_len(body, env, open), *lower)
            } else {
                0
            }
        }
        Node::Capture { num, body } => kept_len(*num, body, env, open, min_len, &env.lens.min, 0),
        Node::Group(body) | Node::Atomic(body) => min_len(body, env, open),
        Node::IfElse { cond, then, els } => {
            let mut len = min_len(cond, env, open);
            if let Some(t) = then {
                len = len.wrapping_add(min_len(t, env, open));
            }
            let elen = els.as_deref().map_or(0, |e| min_len(e, env, open));
            len.min(elen)
        }
        Node::Fail => INFINITE,
        _ => 0,
    }
}

/// Group `g`'s length, as a backreference to it measures it: through
/// `len` on the group's body, kept in `kept`, `open_len` while the group
/// is open.
fn group_len(
    g: usize,
    env: &Env<'_>,
    open: &mut Vec<usize>,
    len: fn(&Node, &Env<'_>, &mut Vec<usize>) -> u32,
    kept: &RefCell<Vec<Option<u32>>>,
    open_len: u32,
) -> u32 {
    match env.caps.get(g).copied().flatten() {
        Some(body) => kept_len(g, body, env, open, len, kept, open_len),
        None => 0,
    }
}

/// `node_max_byte_len`.
pub fn max_byte_len(n: &Node, env: &Env<'_>) -> u32 {
    max_len(n, env, &mut Vec::new())
}

fn max_len(n: &Node, env: &Env<'_>, open: &mut Vec<usize>) -> u32 {
    match n {
        Node::List(xs) => xs
            .iter()
            .fold(0, |acc, x| distance_add(acc, max_len(x, env, open))),
        Node::Alt(xs) => xs.iter().map(|x| max_len(x, env, open)).max().unwrap_or(0),
        Node::Str { bytes, .. } => byte_len(bytes.len()),
        Node::Class(_) | Node::Word { .. } | Node::Any { .. } => MBC_MAXLEN,
        Node::Backref {
            groups,
            recursive,
            level,
            ..
        } => {
            if *recursive {
                return if level.is_some() { INFINITE } else { 0 };
            }
            groups
                .iter()
                .map(|&g| group_len(g, env, open, max_len, &env.lens.max, INFINITE))
                .max()
                .unwrap_or(0)
        }
        Node::Quant { body, upper, .. } => {
            if *upper == Some(0) {
                return 0;
            }
            let len = max_len(body, env, open);
            if len == 0 {
                0
            } else {
                upper.map_or(INFINITE, |u| distance_multiply(len, u))
            }
        }
        Node::Capture { num, body } => {
            kept_len(*num, body, env, open, max_len, &env.lens.max, INFINITE)
        }
        Node::Group(body) | Node::Atomic(body) => max_len(body, env, open),
        Node::IfElse { cond, then, els } => {
            let mut len = max_len(cond, env, open);
            if let Some(t) = then {
                len = distance_add(len, max_len(t, env, open));
            }
            let elen = els.as_deref().map_or(0, |e| max_len(e, env, open));
            len.max(elen)
        }
        _ => 0,
    }
}

/// Whether a class compiles to a multibyte part or is negated (`mbuf`, or
/// `IS_NCCLASS_NOT`).
fn class_is_wide(cc: &Class) -> bool {
    !cc.ranges.is_empty() || cc.not
}

/// `optimize_nodes`.
#[expect(
    clippy::too_many_lines,
    reason = "Oniguruma's one switch over the node kinds; kept whole to stay comparable"
)]
fn optimize(n: &Node, env: &Env<'_>, mm: Mml) -> OptNode {
    let mut opt = OptNode::bound(mm);
    match n {
        Node::List(xs) => {
            let mut nmm = mm;
            for x in xs {
                let mut xo = optimize(x, env, nmm);
                nmm.add(xo.len);
                opt.concat(&mut xo);
            }
        }
        Node::Alt(xs) => {
            for (i, x) in xs.iter().enumerate() {
                let xo = optimize(x, env, mm);
                if i == 0 {
                    opt = xo;
                } else {
                    opt.alt_merge(&xo);
                }
            }
        }
        Node::Empty => opt.sb.concat_str(&[]),
        Node::Str { bytes, .. } => {
            opt.sb.concat_str(bytes);
            if let Some(&b) = bytes.first() {
                opt.map.add(b);
            }
            opt.len = Mml::new(byte_len(bytes.len()), byte_len(bytes.len()));
        }
        Node::Class(cc) => {
            if class_is_wide(cc) {
                opt.len = Mml::new(1, MBC_MAXLEN);
            } else {
                // The class's bytes, by its set bits.
                for (k, &word) in (0u8..).zip(cc.bits.iter()) {
                    let mut w = word;
                    while w != 0 {
                        let bit = u8::try_from(w.trailing_zeros()).unwrap_or(0);
                        opt.map.add(k * 64 + bit);
                        w &= w - 1;
                    }
                }
                opt.len = Mml::new(1, 1);
            }
        }
        Node::Word { .. } | Node::Any { .. } => opt.len = Mml::new(1, MBC_MAXLEN),
        Node::Anchor(a) => match a {
            Anchor::BeginBuf => opt.anc.add(BEGIN_BUF),
            Anchor::BeginPosition => opt.anc.add(BEGIN_POSITION),
            Anchor::BeginLine => opt.anc.add(BEGIN_LINE),
            Anchor::EndBuf => opt.anc.add(END_BUF),
            Anchor::SemiEndBuf => opt.anc.add(SEMI_END_BUF),
            Anchor::EndLine => opt.anc.add(END_LINE),
            _ => {}
        },
        Node::Look {
            behind: false,
            not: false,
            body,
        } => {
            let xo = optimize(body, env, mm);
            if !xo.sb.s.is_empty() {
                opt.spr = xo.sb.clone();
            } else if !xo.sm.s.is_empty() {
                opt.spr = xo.sm.clone();
            }
            opt.spr.reach_end = false;
            if xo.map.value > 0 {
                opt.map = xo.map;
            }
        }
        Node::Look {
            behind: false,
            not: true,
            ..
        } => opt.anc.add(PREC_READ_NOT),
        Node::LookBehind { not: false, .. } => opt.anc.add(LOOK_BEHIND),
        Node::Backref { .. } => {
            opt.len = Mml::new(min_byte_len(n, env), max_byte_len(n, env));
        }
        Node::Quant {
            body,
            lower,
            upper,
            greedy,
            ..
        } => {
            if *upper == Some(0) {
                opt.len = Mml::new(0, 0);
                return opt;
            }
            let xo = optimize(body, env, mm);
            if *lower > 0 {
                opt = xo.clone();
                if !xo.sb.s.is_empty() && xo.sb.reach_end {
                    let mut i = 2;
                    while i <= *lower && !opt.sb.is_full() {
                        if opt.sb.concat(&xo.sb) {
                            break;
                        }
                        i += 1;
                    }
                    if i < *lower {
                        opt.sb.reach_end = false;
                    }
                }
                if Some(*lower) != *upper {
                    opt.sb.reach_end = false;
                    opt.sm.reach_end = false;
                }
                if *lower > 1 {
                    opt.sm.reach_end = false;
                }
            }
            let max = match upper {
                None => {
                    if mm.max == 0
                        && *greedy
                        && let Node::Any { multiline } = **body
                    {
                        opt.anc.add(if multiline {
                            ANYCHAR_INF_ML
                        } else {
                            ANYCHAR_INF
                        });
                    }
                    if xo.len.max > 0 { INFINITE } else { 0 }
                }
                Some(u) => distance_multiply(xo.len.max, *u),
            };
            let min = distance_multiply(xo.len.min, *lower);
            opt.len = Mml::new(min, max);
        }
        Node::Atomic(body) | Node::Group(body) => opt = optimize(body, env, mm),
        Node::Capture { num, body } => {
            opt = optimize(body, env, mm);
            if opt.anc.has(ANYCHAR_INF | ANYCHAR_INF_ML) && env.is_backrefed(*num) {
                opt.anc.remove(ANYCHAR_INF | ANYCHAR_INF_ML);
            }
        }
        Node::IfElse {
            cond,
            then,
            els: Some(e),
        } => {
            let mut nmm = mm;
            let mut xo = optimize(cond, env, nmm);
            nmm.add(xo.len);
            opt.concat(&mut xo);
            if let Some(t) = then {
                let mut xo = optimize(t, env, nmm);
                opt.concat(&mut xo);
            }
            let xo = optimize(e, env, mm);
            opt.alt_merge(&xo);
        }
        _ => {}
    }
    opt
}

/// `set_optimize_info_from_tree`.
pub fn info(root: &Node, env: &Env<'_>) -> Info {
    let opt = optimize(root, env, Mml::default());
    let mut anchor =
        opt.anc.left & (BEGIN_BUF | BEGIN_POSITION | ANYCHAR_INF | ANYCHAR_INF_ML | LOOK_BEHIND);
    if opt.anc.left & (LOOK_BEHIND | PREC_READ_NOT) != 0 {
        anchor &= !ANYCHAR_INF_ML;
    }
    anchor |= opt.anc.right & (END_BUF | SEMI_END_BUF | PREC_READ_NOT);
    let (anc_dist_min, anc_dist_max) = if anchor & (END_BUF | SEMI_END_BUF) != 0 {
        (opt.len.min, opt.len.max)
    } else {
        (0, 0)
    };
    let mut info = Info {
        find: Find::None,
        dist_min: 0,
        dist_max: 0,
        threshold_len: 0,
        anchor,
        anc_dist_min,
        anc_dist_max,
        sub_anchor: 0,
    };
    let mut sb = opt.sb.clone();
    let use_map = if !opt.sb.s.is_empty() || !opt.sm.s.is_empty() {
        select_opt_exact(&mut sb, &opt.sm);
        opt.map.value > 0 && comp_opt_exact_or_map(&sb, &opt.map) > 0
    } else {
        opt.map.value > 0
    };
    if use_map {
        // `set_optimize_map`.
        info.find = Find::Map(opt.map.map);
        info.dist_min = opt.map.mm.min;
        info.dist_max = opt.map.mm.max;
        if info.dist_min != INFINITE {
            info.threshold_len = distance_add(info.dist_min, 1);
        }
        info.sub_anchor |= opt.map.anc.left & BEGIN_LINE;
        info.sub_anchor |= opt.map.anc.right & END_LINE;
    } else if !sb.s.is_empty() {
        // `set_optimize_exact`.
        info.dist_min = sb.mm.min;
        info.dist_max = sb.mm.max;
        if info.dist_min != INFINITE {
            info.threshold_len = distance_add(info.dist_min, byte_len(sb.s.len()));
        }
        info.find = Find::Exact(Box::from(&*sb.s));
        info.sub_anchor |= sb.anc.left & BEGIN_LINE;
        info.sub_anchor |= sb.anc.right & END_LINE;
    } else if opt.sb.s.is_empty() && opt.sm.s.is_empty() {
        info.sub_anchor |= opt.anc.left & BEGIN_LINE;
        if opt.len.max == 0 {
            info.sub_anchor |= opt.anc.right & END_LINE;
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::{Find, INFINITE};

    /// The string a search looks for and how far into a match it lies, as
    /// `ONIG_DEBUG_COMPILE` prints them for jq 1.8.1's Oniguruma.
    fn info(pattern: &str) -> (Find, u32, u32) {
        let parsed = crate::parse::parse(
            pattern.as_bytes(),
            crate::parse::Options {
                ignorecase: false,
                extend: false,
                multiline: false,
                singleline: true,
            },
        )
        .expect("compiles");
        let program = crate::compile::compile(&parsed.root, &parsed.lens);
        (
            program.info.find,
            program.info.dist_min,
            program.info.dist_max,
        )
    }

    /// A group's length is the one first measured, another group then
    /// open counting as nothing, and later backreferences to it see that
    /// one (T-092). Measured afresh each time, the first was 85, the
    /// second 3 and the third 6.
    #[test]
    fn a_group_keeps_its_first_measured_length() {
        let exact = |b: &[u8]| Find::Exact(b.into());
        assert_eq!(
            info(&r"(\2\1?(\5\3%\7)e)".repeat(4)),
            (exact(b"%"), 27, INFINITE)
        );
        assert_eq!(
            info(
                r"((((?:\2xy?\9{0,2}=|\2?\6+a)))%((\w(?:.{1,3}\9\5?|\4[ab]?\8\8)+)(?:xy*|(a\8\1\3){2}(\9a[ab]\5)e(\8*?)|(a\4{0,2})\5a))\w){0,2}.\6(a)\9{1,3}"
            ),
            (exact(b"a"), 2, INFINITE)
        );
        assert_eq!(
            info(
                r"(\6*?\8.\1\2)(b(\3){1,3})\9b%.{1,3}((?:=e{2}(?:\8(?:\1=*|\5{2})(a*?\4{1,3}\1\3)a(\3xy*?xy.)|(\8)%)ab|\3\3{1,3}(\7.(\1[ab]))?%|.((\7[ab]*?\2%=)(\4a\7[ab]+))[ab]))a\w{0,2}"
            ),
            (exact(b"b"), 4, INFINITE)
        );
    }
}

// Rust guideline compliant 2026-05-18
