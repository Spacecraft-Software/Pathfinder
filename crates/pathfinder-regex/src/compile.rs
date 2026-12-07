// SPDX-FileCopyrightText: 2002-2024 K.Kosako
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: BSD-2-Clause AND (GPL-3.0-or-later OR MIT)

//! The tree as a program for [`crate::exec`], in the shapes Oniguruma
//! compiles it to (`compile_tree` in `src/regcomp.c`): the shapes decide
//! where an empty iteration ends a loop and what an atomic group cuts, so
//! they are kept even where a simpler program would find a match too.

use crate::ast::{Anchor, Class, Node};
use crate::enc;

/// `QUANTIFIER_EXPAND_LIMIT_SIZE`: how many instructions a quantifier may
/// be unrolled into before it gets a counter.
const QUANTIFIER_EXPAND_LIMIT_SIZE: usize = 10;

/// An instruction (`OP_*`). Jump targets are absolute.
#[derive(Clone, Debug)]
pub enum Op {
    Str(Box<[u8]>),
    Class(Box<Class>),
    Any {
        multiline: bool,
    },
    Word {
        not: bool,
    },
    Anchor(Anchor),
    Push(usize),
    /// `OP_PUSH_OR_JUMP_EXACT1`: pushes `to` where the text has `c` next,
    /// jumps to it elsewhere.
    PushOrJumpExact1 {
        to: usize,
        c: u8,
    },
    /// `OP_PUSH_IF_PEEK_NEXT`: pushes `to` only where the text has `c`
    /// next.
    PushIfPeekNext {
        to: usize,
        c: u8,
    },
    /// `OP_ANYCHAR_STAR` and its kin: `.*` in one instruction, pushing
    /// the way on before each character, or only before each `peek`.
    AnyStar {
        multiline: bool,
        peek: Option<u8>,
    },
    Jump(usize),
    /// Drops the top of the stack (`OP_POP`).
    Pop,
    Fail,
    MemStart(usize),
    MemEnd(usize),
    EmptyCheckStart(usize),
    /// Skips the next instruction when the body matched nothing.
    /// `memst` holds the groups (bits 1 to 31) whose captures decide
    /// whether an iteration was empty (`OP_EMPTY_CHECK_END_MEMST`); 0 for
    /// the plain check.
    EmptyCheckEnd {
        id: usize,
        memst: u32,
    },
    Repeat {
        id: usize,
        greedy: bool,
        /// Where the loop goes on after it.
        after: usize,
    },
    RepeatInc {
        id: usize,
        greedy: bool,
        /// Where the loop's body starts.
        body: usize,
    },
    /// Pushes a mark with the position (`OP_MARK`).
    Mark(usize),
    CutToMark {
        id: usize,
        restore_pos: bool,
    },
    /// Unwinds the stack, undoing captures, down to and with the mark.
    PopToMark(usize),
    /// Moves back this many characters, or fails (`OP_STEP_BACK_START`).
    StepBack(u32),
    Backref {
        groups: Box<[usize]>,
        icase: bool,
    },
    BackrefCheck(Box<[usize]>),
    SaveKeep,
    UpdateKeep,
    End,
}

/// A compiled pattern.
#[derive(Clone, Debug)]
pub struct Program {
    pub ops: Vec<Op>,
    /// Each repeat counter's bounds; `None` for no upper bound.
    pub repeats: Vec<(u32, Option<u32>)>,
    /// Where a search looks for a match ([`crate::opt`]).
    pub info: crate::opt::Info,
}

/// Compiles a tuned tree (`compile_tree`, then `OP_END`), going on from
/// the group lengths tuning measured.
pub fn compile(root: &Node, lens: &crate::opt::Lens) -> Program {
    let mut caps = Vec::new();
    collect_captures(root, &mut caps);
    let mut backrefed = Vec::new();
    collect_backrefs(root, &mut backrefed);
    backrefed.sort_unstable();
    backrefed.dedup();
    let env = crate::opt::Env {
        caps: &caps,
        backrefed: &backrefed,
        lens,
    };
    // `set_optimize_info_from_tree` before `compile_tree`, as
    // `onig_compile` runs them: the lengths a group keeps are those
    // measured first ([`crate::opt::Lens`]).
    let info = crate::opt::info(root, &env);
    let mut c = Compiler {
        ops: Vec::new(),
        repeats: Vec::new(),
        empty_checks: 0,
        marks: 0,
        has_keep: false,
        env: &env,
        memst: empty_status(root, &env),
    };
    c.has_keep = has_keep(root);
    c.tree(root);
    if c.has_keep {
        c.ops.push(Op::UpdateKeep);
    }
    c.ops.push(Op::End);
    Program {
        ops: c.ops,
        repeats: c.repeats,
        info,
    }
}

/// A node's identity while the tree is not changed.
fn node_id(n: &Node) -> usize {
    std::ptr::from_ref(n) as usize
}

/// `quantifiers_memory_node_info`: whether a repeat's body captures.
fn has_capture(n: &Node) -> bool {
    match n {
        Node::Capture { .. } => true,
        Node::Quant { upper: Some(0), .. } => false,
        _ => children(n).into_iter().any(has_capture),
    }
}

/// `set_empty_repeat_node_trav` and `set_empty_status_check_trav`: for
/// each repeat that can match nothing and holds a group backreferenced
/// from outside it, the group's bit (`MEM_STATUS_LIMIT_ON`, groups 1 to
/// 31), which makes its empty check look at the group's captures.
fn empty_status(root: &Node, env: &crate::opt::Env<'_>) -> std::collections::HashMap<usize, u32> {
    let mut out = std::collections::HashMap::new();
    if env.backrefed.is_empty() {
        return out;
    }
    let mut ern: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    empty_repeat_nodes(root, None, env, &mut ern);
    let mut ancestors = Vec::new();
    status_checks(root, &ern, &mut ancestors, &mut out);
    out
}

/// `set_empty_repeat_node_trav`: each backreferenced group's innermost
/// repeat that can match nothing, not counting through a positive
/// lookaround.
fn empty_repeat_nodes(
    n: &Node,
    empty: Option<usize>,
    env: &crate::opt::Env<'_>,
    ern: &mut std::collections::HashMap<usize, usize>,
) {
    match n {
        Node::Look {
            not: false, body, ..
        }
        | Node::LookBehind {
            not: false, body, ..
        } => empty_repeat_nodes(body, None, env, ern),
        Node::Quant { body, upper, .. } => {
            let empty = if emptiness(body, *upper, env) {
                Some(node_id(n))
            } else {
                empty
            };
            empty_repeat_nodes(body, empty, env, ern);
        }
        Node::Capture { num, body } => {
            empty_repeat_nodes(body, empty, env, ern);
            if let Some(e) = empty
                && env.is_backrefed(*num)
            {
                ern.insert(*num, e);
            }
        }
        _ => {
            for c in children(n) {
                empty_repeat_nodes(c, empty, env, ern);
            }
        }
    }
}

/// `set_empty_status_check_trav`: a backreference outside its group's
/// empty repeat turns that repeat's check on for the group.
fn status_checks(
    n: &Node,
    ern: &std::collections::HashMap<usize, usize>,
    ancestors: &mut Vec<usize>,
    out: &mut std::collections::HashMap<usize, u32>,
) {
    let groups = match n {
        Node::Backref { groups, .. } | Node::BackrefCheck { groups } => Some(groups),
        _ => None,
    };
    for &g in groups.into_iter().flatten() {
        if let Some(&q) = ern.get(&g)
            && !ancestors.contains(&q)
        {
            let bits = out.entry(q).or_insert(0);
            if (1..32).contains(&g) {
                *bits |= 1 << g;
            }
        }
    }
    ancestors.push(node_id(n));
    for (i, c) in children(n).into_iter().enumerate() {
        // `set_parent_node_trav` links each item of a list or an
        // alternation to the cell holding it, and only the first cell to
        // the node above: from any later item `is_ancestor_node` sees no
        // further up.
        if i > 0 && matches!(n, Node::List(_) | Node::Alt(_)) {
            status_checks(c, ern, &mut Vec::new(), out);
        } else {
            status_checks(c, ern, ancestors, out);
        }
    }
    ancestors.pop();
}

/// Each capture group's tuned body, by number.
fn collect_captures<'a>(n: &'a Node, out: &mut Vec<Option<&'a Node>>) {
    if let Node::Capture { num, body } = n {
        if out.len() <= *num {
            out.resize(*num + 1, None);
        }
        out[*num] = Some(body);
    }
    for c in children(n) {
        collect_captures(c, out);
    }
}

/// The groups a backreference names (`backrefed_mem`).
fn collect_backrefs(n: &Node, out: &mut Vec<usize>) {
    if let Node::Backref { groups, .. } | Node::BackrefCheck { groups } = n {
        out.extend(groups);
    }
    for c in children(n) {
        collect_backrefs(c, out);
    }
}

/// A node's children.
fn children(n: &Node) -> Vec<&Node> {
    match n {
        Node::List(xs) | Node::Alt(xs) => xs.iter().collect(),
        Node::Look { body, .. }
        | Node::LookBehind { body, .. }
        | Node::Quant { body, .. }
        | Node::Atomic(body)
        | Node::Capture { body, .. }
        | Node::Group(body) => vec![body],
        Node::IfElse { cond, then, els } => {
            let mut v: Vec<&Node> = vec![cond];
            v.extend(then.as_deref());
            v.extend(els.as_deref());
            v
        }
        _ => Vec::new(),
    }
}

fn has_keep(n: &Node) -> bool {
    match n {
        Node::Keep => true,
        Node::List(xs) | Node::Alt(xs) => xs.iter().any(has_keep),
        Node::Look { body, .. }
        | Node::LookBehind { body, .. }
        | Node::Quant { body, .. }
        | Node::Atomic(body)
        | Node::Capture { body, .. }
        | Node::Group(body) => has_keep(body),
        Node::IfElse { cond, then, els } => {
            has_keep(cond)
                || then.as_deref().is_some_and(has_keep)
                || els.as_deref().is_some_and(has_keep)
        }
        _ => false,
    }
}

struct Compiler<'e> {
    ops: Vec<Op>,
    repeats: Vec<(u32, Option<u32>)>,
    empty_checks: usize,
    marks: usize,
    has_keep: bool,
    env: &'e crate::opt::Env<'e>,
    /// Each repeat's `empty_status_mem`, by node.
    memst: std::collections::HashMap<usize, u32>,
}

impl Compiler<'_> {
    fn here(&self) -> usize {
        self.ops.len()
    }

    fn mark(&mut self) -> usize {
        self.marks += 1;
        self.marks - 1
    }

    /// Emits a placeholder to patch once its target is known.
    fn hole(&mut self) -> usize {
        self.ops.push(Op::Fail);
        self.ops.len() - 1
    }

    #[expect(
        clippy::too_many_lines,
        reason = "Oniguruma's one switch over the node kinds; kept whole to stay comparable"
    )]
    fn tree(&mut self, n: &Node) {
        match n {
            Node::Empty => {}
            Node::Str { bytes, .. } => {
                if !bytes.is_empty() {
                    self.ops.push(Op::Str(bytes.clone().into_boxed_slice()));
                }
            }
            Node::Class(cc) => self.ops.push(Op::Class(cc.clone())),
            Node::Word { not } => self.ops.push(Op::Word { not: *not }),
            Node::Any { multiline } => self.ops.push(Op::Any {
                multiline: *multiline,
            }),
            Node::Anchor(a) => self.ops.push(Op::Anchor(*a)),
            Node::List(xs) => {
                for x in xs {
                    self.tree(x);
                }
            }
            Node::Alt(xs) => {
                let mut jumps = Vec::new();
                for (i, x) in xs.iter().enumerate() {
                    if i + 1 < xs.len() {
                        let push = self.hole();
                        self.tree(x);
                        jumps.push(self.hole());
                        self.ops[push] = Op::Push(self.here());
                    } else {
                        self.tree(x);
                    }
                }
                let end = self.here();
                for j in jumps {
                    self.ops[j] = Op::Jump(end);
                }
            }
            Node::Capture { num, body } => {
                self.ops.push(Op::MemStart(*num));
                self.tree(body);
                self.ops.push(Op::MemEnd(*num));
            }
            Node::Group(body) => self.tree(body),
            Node::Atomic(body) => {
                if let Some((qb, lower)) = strict_real_repeat(body) {
                    // `STRICT_REAL_REPEAT`: `(?>a*)` as a loop that pops
                    // each way out it pushed.
                    for _ in 0..lower {
                        self.tree(qb);
                    }
                    let top = self.here();
                    let push = self.hole();
                    self.tree(qb);
                    self.ops.push(Op::Pop);
                    self.ops.push(Op::Jump(top));
                    self.ops[push] = Op::Push(self.here());
                    return;
                }
                let id = self.mark();
                self.ops.push(Op::Mark(id));
                self.tree(body);
                self.ops.push(Op::CutToMark {
                    id,
                    restore_pos: false,
                });
            }
            Node::Look {
                behind: false,
                not: false,
                body,
            } => {
                let id = self.mark();
                self.ops.push(Op::Mark(id));
                self.tree(body);
                self.ops.push(Op::CutToMark {
                    id,
                    restore_pos: true,
                });
            }
            Node::Look {
                behind: false,
                not: true,
                body,
            } => {
                // `OP_PUSH`, `OP_MARK`, body, `OP_POP_TO_MARK`, `OP_POP`,
                // `OP_FAIL`.
                let id = self.mark();
                let push = self.hole();
                self.ops.push(Op::Mark(id));
                self.tree(body);
                self.ops.push(Op::PopToMark(id));
                self.ops.push(Op::Pop);
                self.ops.push(Op::Fail);
                self.ops[push] = Op::Push(self.here());
            }
            Node::Look { behind: true, .. } => {
                unreachable!("lookbehinds are tuned into `LookBehind`")
            }
            Node::LookBehind {
                not: false,
                chars,
                body,
            } => {
                // The position is not restored: the body, of a fixed
                // length, is taken to end where it started from, which a
                // start inside a character breaks, as in Oniguruma.
                let id = self.mark();
                self.ops.push(Op::Mark(id));
                self.ops.push(Op::StepBack(*chars));
                self.tree(body);
                self.ops.push(Op::CutToMark {
                    id,
                    restore_pos: false,
                });
            }
            Node::LookBehind {
                not: true,
                chars,
                body,
            } => {
                // `OP_MARK`, `OP_PUSH`, `OP_STEP_BACK_START`, body,
                // `OP_POP_TO_MARK`, `OP_FAIL`, then `OP_POP`.
                let id = self.mark();
                self.ops.push(Op::Mark(id));
                let push = self.hole();
                self.ops.push(Op::StepBack(*chars));
                self.tree(body);
                self.ops.push(Op::PopToMark(id));
                self.ops.push(Op::Fail);
                self.ops[push] = Op::Push(self.here());
                self.ops.push(Op::Pop);
            }
            Node::Quant { .. } => self.quant(n),
            Node::Backref { groups, icase, .. } => self.ops.push(Op::Backref {
                groups: groups.clone().into_boxed_slice(),
                icase: *icase,
            }),
            Node::BackrefCheck { groups } => {
                self.ops
                    .push(Op::BackrefCheck(groups.clone().into_boxed_slice()));
            }
            Node::IfElse { cond, then, els } => {
                // `OP_MARK`, `OP_PUSH` else, cond, `OP_CUT_TO_MARK`, then,
                // `OP_JUMP` end, else: `OP_CUT_TO_MARK`, else.
                let id = self.mark();
                self.ops.push(Op::Mark(id));
                let push = self.hole();
                self.tree(cond);
                self.ops.push(Op::CutToMark {
                    id,
                    restore_pos: false,
                });
                if let Some(t) = then {
                    self.tree(t);
                }
                let jump = self.hole();
                self.ops[push] = Op::Push(self.here());
                self.ops.push(Op::CutToMark {
                    id,
                    restore_pos: false,
                });
                if let Some(e) = els {
                    self.tree(e);
                }
                self.ops[jump] = Op::Jump(self.here());
            }
            Node::Keep => self.ops.push(Op::SaveKeep),
            Node::Fail => self.ops.push(Op::Fail),
        }
    }

    /// `compile_quantifier_node`.
    #[expect(
        clippy::too_many_lines,
        reason = "Oniguruma's one function over the quantifier shapes; kept whole to stay comparable"
    )]
    fn quant(&mut self, q: &Node) {
        let Node::Quant {
            body,
            lower,
            upper,
            greedy,
            head_exact,
            next_head_exact,
        } = q
        else {
            return;
        };
        let (lower, upper, greedy) = (*lower, *upper, *greedy);
        let env = self.env;
        let tlen = length(body, env);
        if tlen == 0 {
            return;
        }
        let lower_n = lower as usize;
        let infinite = upper.is_none();
        let expandable = lower <= 1 || tlen.saturating_mul(lower_n) <= QUANTIFIER_EXPAND_LIMIT_SIZE;
        if let Node::Any { multiline } = **body
            && greedy
            && infinite
            && expandable
        {
            for _ in 0..lower {
                self.tree(body);
            }
            self.ops.push(Op::AnyStar {
                multiline,
                peek: next_head_exact.as_deref().map(|s| s[0]),
            });
            return;
        }
        let empty = emptiness(body, upper, env);
        // `BODY_MAY_BE_EMPTY_MEM` with `EMPTY_STATUS_CHECK`.
        let memst = if empty && has_capture(body) {
            self.memst.get(&node_id(q)).copied().unwrap_or(0)
        } else {
            0
        };
        if infinite && expandable {
            // A long body repeated at least once is entered by a jump past
            // the loop's alternative rather than compiled twice.
            let into = if lower == 1 && tlen > QUANTIFIER_EXPAND_LIMIT_SIZE {
                Some(self.hole())
            } else {
                for _ in 0..lower {
                    self.tree(body);
                }
                None
            };
            if greedy {
                // L: `OP_PUSH` out, body, `OP_JUMP` L.
                let top = self.here();
                let push = self.hole();
                let start = self.here();
                self.body_with_check(body, empty, memst);
                self.ops.push(Op::Jump(top));
                let out = self.here();
                self.ops[push] = if let Some(h) = head_exact {
                    Op::PushOrJumpExact1 { to: out, c: h[0] }
                } else if let Some(h) = next_head_exact {
                    Op::PushIfPeekNext { to: out, c: h[0] }
                } else {
                    Op::Push(out)
                };
                if let Some(j) = into {
                    self.ops[j] = Op::Jump(start);
                }
            } else {
                // `OP_JUMP` P, L: body, P: `OP_PUSH` L.
                let jump = self.hole();
                let start = self.here();
                self.body_with_check(body, empty, memst);
                self.ops[jump] = Op::Jump(self.here());
                self.ops.push(Op::Push(start));
                if let Some(j) = into {
                    self.ops[j] = Op::Jump(start);
                }
            }
            return;
        }
        if upper == Some(0) {
            return;
        }
        let upper_n = upper.unwrap_or(0) as usize;
        if !infinite
            && greedy
            && (upper_n == 1 || (tlen + 1).saturating_mul(upper_n) <= QUANTIFIER_EXPAND_LIMIT_SIZE)
        {
            for _ in 0..lower {
                self.tree(body);
            }
            let mut pushes = Vec::new();
            for _ in lower..upper.unwrap_or(0) {
                pushes.push(self.hole());
                self.tree(body);
            }
            let end = self.here();
            for p in pushes {
                self.ops[p] = Op::Push(end);
            }
            return;
        }
        if !greedy && upper == Some(1) && lower == 0 {
            // `??`: `OP_PUSH` body, `OP_JUMP` over it.
            let push = self.hole();
            let jump = self.hole();
            self.ops[push] = Op::Push(self.here());
            self.tree(body);
            self.ops[jump] = Op::Jump(self.here());
            return;
        }
        // `compile_range_repeat_node`.
        let id = self.repeats.len();
        self.repeats.push((lower, upper));
        let rep = self.hole();
        let start = self.here();
        self.body_with_check(body, empty, memst);
        self.ops.push(Op::RepeatInc {
            id,
            greedy,
            body: start,
        });
        self.ops[rep] = Op::Repeat {
            id,
            greedy,
            after: self.here(),
        };
    }

    /// `compile_quant_body_with_empty_check`.
    fn body_with_check(&mut self, body: &Node, empty: bool, memst: u32) {
        if empty {
            let id = self.empty_checks;
            self.empty_checks += 1;
            self.ops.push(Op::EmptyCheckStart(id));
            self.tree(body);
            self.ops.push(Op::EmptyCheckEnd { id, memst });
        } else {
            self.tree(body);
        }
    }
}

/// Whether a repeat's body can match nothing, so that an iteration needs
/// an empty check (`qn->emptiness`, set by `tune_quant`).
fn emptiness(body: &Node, upper: Option<u32>, env: &crate::opt::Env<'_>) -> bool {
    upper != Some(0) && crate::opt::min_byte_len(body, env) == 0
}

/// The repeat inside `(?>…)` that compiles as a loop (`STRICT_REAL_REPEAT`):
/// a greedy unbounded one of at most one required character or string.
fn strict_real_repeat(body: &Node) -> Option<(&Node, u32)> {
    match body {
        Node::Quant {
            body,
            lower,
            upper: None,
            greedy: true,
            ..
        } if *lower <= 1 && is_strict_real_node(body) => Some((body, *lower)),
        _ => None,
    }
}

/// `is_strict_real_node`.
fn is_strict_real_node(n: &Node) -> bool {
    match n {
        Node::Str { bytes, .. } => !bytes.is_empty(),
        Node::Class(_) | Node::Word { .. } | Node::Any { .. } => true,
        _ => false,
    }
}

/// How many instructions `n` compiles to (`compile_length_tree`), which
/// decides how a quantifier over it is compiled.
fn length(n: &Node, env: &crate::opt::Env<'_>) -> usize {
    match n {
        Node::Empty => 0,
        Node::Str { bytes, .. } => string_ops(bytes),
        Node::Class(_)
        | Node::Word { .. }
        | Node::Any { .. }
        | Node::Anchor(_)
        | Node::Backref { .. }
        | Node::BackrefCheck { .. }
        | Node::Keep
        | Node::Fail => 1,
        Node::List(xs) => xs.iter().map(|x| length(x, env)).sum(),
        Node::Alt(xs) => {
            let n = xs.len();
            xs.iter().map(|x| length(x, env)).sum::<usize>() + 2 * n.saturating_sub(1)
        }
        Node::Group(body) => length(body, env),
        Node::Atomic(body) => match strict_real_repeat(body) {
            Some((qb, lower)) => {
                let tlen = length(qb, env);
                tlen * lower as usize + 1 + tlen + 1 + 1
            }
            None => length(body, env) + 2,
        },
        Node::Capture { body, .. }
        | Node::Look {
            not: false, body, ..
        } => length(body, env) + 2,
        Node::Look {
            not: true, body, ..
        } => length(body, env) + 5,
        Node::LookBehind {
            not: false, body, ..
        } => length(body, env) + 3,
        Node::LookBehind {
            not: true, body, ..
        } => length(body, env) + 6,
        Node::IfElse { cond, then, els } => {
            let len = |n: Option<&Node>| n.map_or(0, |n| length(n, env));
            length(cond, env) + len(then.as_deref()) + len(els.as_deref()) + 5
        }
        Node::Quant {
            body,
            lower,
            upper,
            greedy,
            ..
        } => quant_length(body, *lower, *upper, *greedy, env),
    }
}

/// `compile_length_quantifier_node`.
fn quant_length(
    body: &Node,
    lower: u32,
    upper: Option<u32>,
    greedy: bool,
    env: &crate::opt::Env<'_>,
) -> usize {
    let tlen = length(body, env);
    if tlen == 0 {
        return 0;
    }
    let lower_n = lower as usize;
    let expandable = lower <= 1 || tlen.saturating_mul(lower_n) <= QUANTIFIER_EXPAND_LIMIT_SIZE;
    if matches!(body, Node::Any { .. }) && greedy && upper.is_none() && expandable {
        return 1 + tlen * lower_n;
    }
    let mod_tlen = if emptiness(body, upper, env) {
        tlen + 2
    } else {
        tlen
    };
    match upper {
        None if expandable => {
            let head = if lower == 1 && tlen > QUANTIFIER_EXPAND_LIMIT_SIZE {
                1
            } else {
                tlen * lower_n
            };
            head + 1 + mod_tlen + 1
        }
        Some(0) => 0,
        Some(u)
            if greedy
                && (u == 1
                    || (tlen + 1).saturating_mul(u as usize) <= QUANTIFIER_EXPAND_LIMIT_SIZE) =>
        {
            tlen * lower_n + (1 + tlen) * (u as usize - lower_n)
        }
        Some(1) if !greedy && lower == 0 => 2 + tlen,
        _ => mod_tlen + 2,
    }
}

/// The instructions a string compiles to: one per run of characters of
/// one byte length (`compile_length_string_node`).
fn string_ops(b: &[u8]) -> usize {
    let mut n = 0;
    let mut prev = 0;
    let mut i = 0;
    while i < b.len() {
        let l = enc::len(b, i);
        if l != prev {
            n += 1;
            prev = l;
        }
        i += l;
    }
    n
}
