<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# Pathfinder — Extensions Plan

MVP: M25–M26 — Pathfinder 0.3: faster than jq

The plan for [`extensions-prd.md`](extensions-prd.md). Milestone and item
numbers continue from [`PLAN.md`](../../PLAN.md).

Every milestone keeps the ratchets of `PLAN.md`: jq 1.8.1's suite at 820/820,
the differential suite at 100% under the name `jq`, and no workload slower
than before. Every jq behaviour is measured against jq 1.8.1's release
binary before it is written down (PRD R-041). Each milestone from M26 on
ends in a release with its own 24 h fuzz run.

## M25 — The extension gate

Everything after this milestone stands behind it, so it comes first.

- [ ] P-083 A table of extension flags, read only under the native names; under `jq` each is rejected as an unknown flag, with jq's text and exit 2 (R-018)
- [ ] P-084 `--describe` and `--schema` list the extension flags from the same table (`src/describe.rs`)
- [ ] P-085 A differential test per extension flag under the name `jq`, in an agent environment
- [ ] P-086 The engine and `jqargs` fuzz targets reach the extension flags (R-039)

## M26 — Faster than jq, version 0.3

Each item is measured before and after with `bench/` (cycles) and
`hyperfine` (wall time), and stays at zero differences on the tools PRD
R-023 names. These changes keep every answer, so they apply under every name.

- [ ] P-087 Baseline: every `bench/` and `DIVERGENCES.md` workload measured on one build, `-r .text` and `@base64` included
- [ ] P-088 Patterns compiled once, compiling leaner (PR #27, T-088): `test` and `match` below jq
- [ ] P-089 JSON lines: newlines found in bulk; jq's `fgets` positions worked out again only when an error reports one
- [ ] P-090 Projection: keys a filter never reads are skipped by the reader, not built
- [ ] P-091 Parallel inputs for filters that keep no state between inputs, output written in input order; adopted only if it measures faster (R-024)
- [ ] P-092 A multi-path update writes in place when nothing else holds the value, paths still found before any is written (T-086)
- [ ] P-093 The regex matcher's inner loop: smaller instructions and backtrack entries, the backtrack count unchanged
- [ ] P-094 The math builtins: check that FMA reaches the instruction, not a call; `tools/math-diff.py` with and without `--no-fma`
- [ ] P-095 Process start: the engine's definitions compiled at build time or when first reached
- [ ] P-096 Raw string output (`-r`) and `@base64`, if P-087 still finds them slower
- [ ] P-097 Results in `bench/README.md` and `DIVERGENCES.md`: every workload at or below 1.00× jq (R-022)
- [ ] P-098 24 h of fuzzing clean on the release commit (R-039)
- [ ] P-099 README, AGENTS.md, SKILL.md, the Texinfo manual and `DIVERGENCES.md` describe the extension gate and the figures
- [ ] P-100 Version 0.3.0; Bravais on it

## M27 — Errors that explain, version 0.4

Native names only, and the default there (R-042); under `jq` the report
stays jq's, byte for byte.

- [ ] P-101 A runtime error carries the span of the term that raised it; rendered as line, column and the source line underlined (R-025)
- [ ] P-102 The input's place: file, the value's ordinal number, its line and column, from the reader (R-026)
- [ ] P-103 The path from the input value to the failing one, for path chains, computed only when an error is raised (R-026)
- [ ] P-104 Both operands shown with their types and a short preview, where jq cuts the value to 11 bytes
- [ ] P-105 Hints with a certain cause: a missing key before `[]`, `.foo-bar`, an undefined `$name` (R-027)
- [ ] P-106 An undefined name: the nearest jq 1.8.1 builtins by edit distance, and the arities the name does have (R-027)
- [ ] P-107 Input parse errors: the line, the text around the error and a caret; a cause named only when the bytes show it (R-028)
- [ ] P-108 JSON mode: one CLI Standard error object per error on stderr, fields present only when known (R-029)
- [ ] P-109 `--jq-errors` gives jq's text back under a native name (R-042)
- [ ] P-110 `--exit-codes=native`: one exit status per kind of failure, listed in `--schema`; jq's codes without it (R-043)
- [ ] P-111 Lints, off with `--no-lint`: `select(.a = 1)`, nested quantifiers (optional)
- [ ] P-112 24 h of fuzzing clean on the release commit (R-039)
- [ ] P-113 README, AGENTS.md, SKILL.md and the Texinfo manual describe the error reports and both new flags
- [ ] P-114 Version 0.4.0; Bravais on it

## M28 — Where jq gives up, version 0.5

Each item is a flag under the native names (R-021).

- [ ] P-115 Measure first: jq 1.8.1's limits on memory, nesting depth, string length and regex backtracking, and what it prints at each
- [ ] P-116 `--max-memory`: an allocation count checked at each evaluation step, `try_reserve` where strings and arrays grow; the error names the term at work (R-031)
- [ ] P-117 `--timeout`, with the same report (R-031)
- [ ] P-118 A linear-time regex engine from the same parsed pattern, for patterns without backreference, lookaround or atomic group; `tools/regex-diff.py` agrees wherever Oniguruma completes (R-032)
- [ ] P-119 `--lenient`: a value that does not parse is reported and skipped; non-zero exit at the end (R-033)
- [ ] P-120 Streaming evaluation of path-only filters on documents larger than memory, same output (R-034)
- [ ] P-121 `--exact` numbers (optional)
- [ ] P-122 `--in-place`, atomic (optional)
- [ ] P-123 Raw input keeping NUL bytes and non-UTF-8 bytes (optional)
- [ ] P-124 YAML, TOML and CSV behind explicit flags (optional)
- [ ] P-125 24 h of fuzzing clean with every extension flag reached (R-039)
- [ ] P-126 README, AGENTS.md, SKILL.md, the Texinfo manual and `DIVERGENCES.md` describe each new flag
- [ ] P-127 Version 0.5.0; Bravais on it
