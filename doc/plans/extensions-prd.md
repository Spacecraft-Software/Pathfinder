<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# Pathfinder — Extensions PRD

MVP: M25–M26 — Pathfinder 0.3: faster than jq

**Status:** draft, 2026-12-07. **Baseline:** jq 1.8.1 and Pathfinder 0.2.0.
**Plan:** [`extensions-plan.md`](extensions-plan.md). Identifiers continue
from [`PRD.md`](../../PRD.md) and [`PLAN.md`](../../PLAN.md), so none is
reused.

## 1. Problem

Pathfinder 0.2 answers as jq 1.8.1 does, and that is the product under the
name `jq`. Matching jq means matching its weak spots too:

- **It is slower than jq on some workloads.** Measured on 2026-12-02
  (`doc/DIVERGENCES.md`, mean wall time, byte-identical output):

  | Workload | jq 1.8.1 | Pathfinder 0.2.0 |
  |---|---:|---:|
  | `select(.active) \| .id` on 30 MB of JSON lines | 680 ms | 830 ms |
  | `test` over 100 000 short strings | 473 ms | 725 ms |
  | `match(…; "g")` over the same strings | 442 ms | 458 ms |
  | `.[0,1] \|= 1`, 300 rounds on 100 000 elements | 127 ms | 236 ms |
  | a `capture` that gives up at the retry limit | 508 ms | 930 ms |
  | `sin + log + pow` over 1 000 000 numbers | 954 ms | 1070 ms |
  | `-n 1` (process start) | 1 ms | 2 ms |

  PR #27 already brings `test` and `match` to 438 ms and 215 ms; it waits
  for its 24 h fuzz run. The cycle counts of 2026-10-11 (`bench/README.md`)
  also had `-r .text` on lines at 1.30× jq and `@base64` at 1.10×; those
  were not measured again for 0.2.0.

- **jq's runtime errors do not say where.** Measured with jq 1.8.1:

  ```
  $ jq '.users[] | .name.first' e1.json
  jq: error (at e1.json:0): Cannot index number with string "first"
  ```

  The error names neither the term that failed, nor which input value or
  element it was (`.users[1]`), nor the line in the file (`:0` is what jq
  prints). `Cannot iterate over null (null)` does not say which key was
  missing. jq's *compile* errors do mark the place with a caret, but
  `.foo-bar` is reported as `bar/0 is not defined`, `leaf_paths` and `map`
  (no argument) as undefined, with no suggestion.

- **Some runs fail in jq that need not fail.** Seen in this month's fuzz
  triage: on one input jq grew to 3.8 GB and ran out of memory after 51 s,
  where Pathfinder answered in 4 s at 1.6 GB; on another, jq reached 9.4 GB
  before aborting, and Pathfinder aborted too. A regex search gives up after 10 000 000
  backtracks, however simple the pattern. A malformed line in a JSON-lines
  file ends the run.

## 2. Goal

Under its native names, `pathfinder` and `mjq`, Pathfinder is **faster than
jq on every measured workload, explains every error it reports, and
completes runs where jq gives up**, while staying a jq: every filter it runs
is a jq 1.8.1 filter, and under the name `jq` nothing changes.

## 3. Users

- **The daily driver**, who types `mjq` at a terminal and wants to know what
  went wrong and where.
- **Agents**, which read stderr and exit status and act on them: a
  structured error with an exact location and a certain hint saves a round
  trip.
- **Scripts that call `jq`** must not be able to tell that any of this
  exists.

## 4. Requirements

Priority as in `PRD.md`: **mandatory** blocks the MVP, **expected** is in
scope, **optional** never gates a milestone.

### Compatibility guard

- R-018 (mandatory) Under the name `jq`, stdout, stderr and exit status stay
  jq 1.8.1's: the differential suite stays at 100%, the conformance suite at
  820/820, and every flag this PRD adds is rejected as jq rejects an unknown
  flag (jq's text, exit 2).
- R-019 (mandatory) Every filter is a jq 1.8.1 filter. No new builtin, no
  new syntax; what jq 1.8.1 rejects at compile time is rejected under every
  name (PRD R-004 holds).
- R-020 (mandatory) Under a native name and without an extension flag, stdout
  and exit status are jq's. Only stderr may differ (R-024 to R-028).
- R-021 (mandatory) An extension that changes what a run reads, computes or
  completes (M28) is opt-in by a flag, so a script never depends on one
  without saying so.

### Performance (Standard §3.2)

- R-022 (mandatory) On every workload in `bench/` and in the
  `doc/DIVERGENCES.md` table, Pathfinder is no slower than jq 1.8.1, in wall
  time and in user-space cycles, with byte-identical output. Measured before
  and after every change. Changes that keep output identical apply under
  every name.
- R-023 (mandatory) Performance work never changes an answer: the
  differential and conformance suites, `tools/regex-diff.py`,
  `tools/regex-retry-diff.py`, `tools/math-diff.py` and `tools/time-diff.py`
  stay at zero differences. A regex change keeps Oniguruma's backtrack
  count, because the count decides where a search gives up.
- R-024 (expected) Concurrency is decided by measurement (§3.2): inputs are
  evaluated in parallel only for filters that keep no state between inputs,
  only where it measures faster, and only with output identical to the
  serial run: stdout, stderr, their interleaving and exit status. Where the
  serial path wins, the trade-off is written down.

### Errors (native names)

- R-025 (mandatory) A runtime error points into the filter: line, column,
  and the source line with the failing term underlined.
- R-026 (expected) A runtime error names the input: the file, the value's
  ordinal number, its line and column, and the path from that value to the
  one that failed (`.users[1].name`) where the failing term is a path chain.
- R-027 (expected) A hint is given only when its cause is certain, and never
  guessed (AGENTS.md: "never a guessed one"). Measured cases: a missing key
  before `[]`, `.foo-bar` read as a subtraction, a name jq 1.8.1 does not
  define (nearest names by edit distance, and the arities of the same name),
  an undefined `$name` (`--arg`, `--argjson`).
- R-028 (expected) An input that is not JSON is reported with its line, the
  text around the error and a caret; a likely cause (single quotes, trailing
  comma, comment, `NaN`, byte-order mark) is named only when the bytes at the
  error show it.
- R-029 (mandatory) In JSON mode (the `src/mode.rs` cascade), each error is
  one CLI Standard error object on stderr: code, message, filter span, input
  location, path and hint, each present only when known.
- R-042 (mandatory) The rich report is the default under the native names;
  `--jq-errors` gives jq's text back.
- R-043 (expected) `--exit-codes=native` gives each kind of failure its own
  exit status under the native names: usage, compile error, runtime error,
  input that is not JSON, a resource limit. The codes follow the CLI
  Standard's map (6–125 for Pathfinder's own) and are listed in `--schema`.
  Without the flag the codes are jq's (R-020).
- R-030 (optional) Lints: warnings that change neither output nor exit
  status, off with `--no-lint`. First: `select(.a = 1)`, which is always
  true; nested quantifiers that can backtrack without end.

### Where jq gives up (native names, opt-in)

- R-031 (expected) `--max-memory` and `--timeout` end a run with an error
  that names the filter term at work, not an abort.
- R-032 (expected) A linear-time regex engine for patterns with no
  backreference, lookaround or atomic group, behind a flag: no retry limit,
  and the same match as Oniguruma whenever Oniguruma completes.
- R-033 (expected) `--lenient`: an input value that does not parse is
  reported (file, line, column) and skipped; the run goes on and exits
  non-zero at its end.
- R-034 (expected) Documents larger than memory: a filter that only walks
  paths (`.items[] | .id`) is run on a stream of the input, without building
  the document, with the same output.
- R-035 (optional) `--exact`: integers beyond 2^53 and decimal numbers stay
  exact through arithmetic.
- R-036 (optional) `--in-place`: the result replaces the file atomically
  (written beside it, then renamed).
- R-037 (optional) Raw input that keeps NUL bytes and bytes that are not
  UTF-8 as they are.
- R-038 (optional) YAML, TOML and CSV input and output behind explicit
  flags.

### Stability and process

- R-039 (mandatory) No panic on any input, extensions included: the fuzz
  targets gain the extension flags, and 24 h of fuzzing runs clean before
  each release.
- R-040 (mandatory) The shim crate gains no third-party runtime dependency;
  an engine dependency passes `cargo audit` and is justified in
  `crates/UPSTREAM.md` (PRD R-015).
- R-041 (mandatory) Every jq behaviour these documents state is measured
  against jq 1.8.1's release binary; one not yet measured is marked "to
  measure".

## 5. Non-goals

- Changing anything under the name `jq`.
- A jq dialect: new builtins, new syntax, or accepting what jq rejects.
- Changing the native surface beyond what the CLI Standard requires, apart
  from the flags named here.

## 6. Architecture

- **One binary, two faces.** The name decides the surface (`compat::detect`).
  Error rendering takes the engine's error and the context below and chooses
  jq's text (name `jq`) or the rich report (native names); the engine
  produces one error either way.
- **Errors carry their place.** The front end already keeps every term's
  span in the program text (`src/front.rs`). A runtime error gains the span
  of the term that raised it; the reader (`jq::Position`) already knows the
  file and line of the value it read.
- **Paths only where they are free.** A path chain (`filter::plain_path`)
  records its steps as it walks; other terms add nothing per value. An
  error's path is computed on the error path, never per value.
- **Fast reading of lines.** Line splitting finds newlines in bulk; jq's
  4096-byte `fgets` positions are worked out again from the input only when
  an error must report them.
- **Parallel inputs.** A reader thread splits inputs; workers evaluate a
  filter that the syntax tree shows keeps no state between inputs (no
  `input`, `inputs`, `$__loc__`, `input_line_number`, `debug`, `stderr`,
  `halt`); outputs and diagnostics are buffered per
  input and written in input order.

## 7. Risks

| Risk | Mitigation |
|---|---|
| An extension leaks into the `jq` name | R-018 test per flag; the differential suite runs under the `jq` name in an agent environment |
| A hint is wrong and misleads | R-027: certain causes only; each hint pinned by a test |
| Parallel evaluation reorders output | Per-input buffers written in order; a differential run with parallelism forced on |
| Faster regex changes where a search gives up | R-023: `regex-retry-diff` at every limit from 1 to 10 000 000 |
| Error spans cost time per value | Spans live in the compiled term, read only when an error is raised; benchmarked |

## 8. Success metrics

- Every R-022 workload at ≤ 1.00× jq 1.8.1, recorded in `bench/README.md`
  and `doc/DIVERGENCES.md`.
- Every runtime error under a native name has a filter location; the
  differential and conformance suites unchanged under `jq`.
- 24 h of fuzzing clean on the release build.

## 9. Decisions

Taken by the maintainer on 2026-12-07:

- **Rich errors are the default under the native names**, with
  `--jq-errors` for jq's text (R-042).
- **Exit codes stay jq's unless asked.** 5 for a runtime error, 3 for a
  compile error, 2 for usage, under every name; `--exit-codes=native`
  switches the native names to finer codes (R-043).
- **One release per milestone after the gate:** M25 and M26 are version
  0.3, M27 is 0.4, M28 is 0.5. Each has its own 24 h fuzz run (R-039).
