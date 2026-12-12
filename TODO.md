<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# Pathfinder — TODO

MVP: M18–M20 — Pathfinder engine v0.2: jaq's engine in-tree, in-process, at parity

Task-level steps for [`PLAN.md`](PLAN.md); each names the plan item it
serves. Later milestones are broken down when they start, not before.

## M18 — Import the engine

- [x] T-001 (P-048) Turn the repository into a Cargo workspace; move `src/`, `tests/` and the binary manifest to `crates/pathfinder` without behaviour change; CI, Makefile, Nix and REUSE paths follow
- [x] T-002 (P-049) Unpack jaq 3.1.1's source from nixpkgs, record its commit and hash in `crates/UPSTREAM.md`
- [x] T-003 (P-049) Copy `jaq-core`, `jaq-std`, `jaq-json` and the JSON/raw parts of `jaq-fmts` into `crates/`, renamed; apply `packaging/jaq/0001`–`0015` in order
- [x] T-004 (P-050) Remove the YAML, TOML, CBOR, XML, CSV/TSV readers and writers, `--in-place`, and their dependencies; the feature flags they hang off go too
- [x] T-005 (P-051) Replace `memmap2` with `std::fs::read`; measure file-input cost before and after
- [x] T-006 (P-051) Add `unsafe_code = "forbid"` and Pathfinder's lint set to each new crate; fix or justify every lint
- [x] T-007 (P-052) `REUSE.toml` entries for the imported paths (MIT, jaq's copyright); `LICENSES/MIT.txt`; `CREDITS.md` section for the engine
- [x] T-008 (P-053) `cargo audit`; list each imported dependency with its purpose in `crates/UPSTREAM.md`
- [x] T-009 (P-054) Run jaq's unit tests; replace assertions of jaq-only behaviour with values measured from jq 1.8.1, or delete tests of removed features
- [x] T-010 (P-049) Build a `jaq`-compatible binary from the imported crates and run the existing suites against it as `PATHFINDER_JAQ`: identical to the packaged jaq

## M19 — In-process evaluation

- [x] T-011 (P-055) A run-options struct built from `jqargs::JqArgs`; delete the jq-to-jaq argv translation for the native engine only
- [x] T-012 (P-056) Input readers (stdin, files as one stream, `-R`, `-s`, `-n`, `--seq`, `--raw-input0` refusal kept) in-process, with jq's error locations
- [x] T-013 (P-056) Output writer with jq's formatting options (`-c`, `--indent`, `--tab`, `-S`, `-C`, `-j`, `-r`, `-a`, `--seq`) in-process; `src/post.rs` retired for the native engine
- [x] T-014 (P-057) Exit status, uncaught errors, `halt`, `halt_error` and broken-pipe handling in-process
- [x] T-015 (P-058) `PATHFINDER_ENGINE` switch; `--version`/`--explain` report the engine in use
- [x] T-016 (P-058) CI matrix: differential and conformance on `native` and on `jaq`
- [x] T-017 (P-059) `tests/jq-suite/FLOOR-native`; the conformance runner selects it for the native engine
- [x] T-018 (P-060) `bench/`: startup (`-n .`), 30 MB single-line and line-delimited input, a filter-heavy set, an output-heavy set; record jq 1.8.1, jaq 3.1.1 and native figures
- [x] T-019 (P-061) `cargo fuzz` targets: `jqargs::parse`, `syntax::parse`, and evaluation of fuzzed filters over fuzzed input with a step limit

## M20 — jq's semantics in the engine

Each move: pin the behaviour with differential cases measured on jq 1.8.1
(several repairs have none today), give the engine the behaviour, switch the
repair off for the native engine (`Rewrites::NATIVE`, `prelude::NATIVE`),
and keep it for the jaq engine until P-078.

- [x] T-022 (P-062) Engine errors in jq's wording (indexing, iteration, arithmetic, types); the `catch_wording` rewrite and `_pf_err` off for native
- [x] T-023 (P-062) Builtins whose jq error names them (`startswith`, `endswith`, `ltrimstr`, `test`, `implode`, …) raise jq's error natively
- [x] T-024 (P-063) Assignment creates missing containers and raises jq's errors natively; the `assignment` rewrite, `_pf_vivify` and the `setpath` repair off for native
- [x] T-025 (P-064) `del`, `delpaths` and `L |= empty` keep jq's order and semantics natively; the `delete` rewrite and `_pf_delpaths` off for native
- [x] T-026 (P-065) Fractional indices, `null` and fractional slices, operand order, `/` and `%`, unary minus as jq has them; their rewrites off for native
- [x] T-027 (P-066) The engine's builtins are jq 1.8.1's: names jq lacks removed, the polyfilled ones defined natively (the 28 engine-only names are refused as jq refuses them; the polyfills remain)
- [x] T-029 (P-065) `def f($a): …` binds `a` as a filter too, as jq's desugaring `def f(a): a as $a | …` does; jaq leaves `a` undefined
- [x] T-028 (P-067) The native engine's prelude holds only definitions jq's `builtin.jq` has, each justified; `input_filename` from the driver as jq answers it (done: `input_filename`)
- [ ] T-030 jq's internal builtins a filter may call (`_plus/2`, `_modify/2`, `_negate/0`, `_sort_by_impl/1`, …; `check::JQ_INTERNAL`) defined in the engine, which reports them undefined (optional)

## M21 — One parser

- [x] T-031 (P-068) jaq's loader takes the main module's parser as a parameter (`jaq::Cli`); jaq's parser stays the fallback for what Pathfinder's passes through
- [x] T-032 (P-068) Pathfinder's syntax tree converts to the engine's terms for every construct, as slices of the program text so positions stay true; the native engine compiles from it, and the suites pass unchanged
- [x] T-033 (P-068) The rewrites that only steer jaq's parser (a leading `-`, `.[a].[b]`, …) are off for the native engine
- [x] T-034 (P-069) Syntax errors are reported as jq reports them: `syntax error, unexpected …` with jq's position and exit 3
- [ ] T-035 (P-070) `import`/`include` modules parsed by Pathfinder's parser too (optional)

## M22 — Regular expressions

jq 1.8.1's release binary runs its vendored Oniguruma 6.9.10 with
`ONIG_SYNTAX_PERL_NG`, UTF-8 and `ONIG_OPTION_CAPTURE_GROUP` (`f_match` in
`src/builtin.c`). The engine gets a matcher of its own that behaves as that
one does, its Unicode tables generated from Oniguruma's data files.

- [x] T-038 (P-071) `tools/onig-tables.py` writes Oniguruma 6.9.10's Unicode tables (properties, POSIX brackets, case folding) as Rust from jq's tarball; never edited
- [x] T-039 (P-071) A parser for `ONIG_SYNTAX_PERL_NG` as jq compiles it: escapes, classes and POSIX brackets, `\p{…}`, groups (named, non-capturing, atomic, lookaround, option `(?imx-imx)`, comment), quantifiers greedy/lazy/possessive and `{n,m}` with Oniguruma's literal fallback, backreferences; errors are Oniguruma's `Regex failure: …` text
- [x] T-040 (P-071) A backtracking matcher on byte positions with Oniguruma's stack discipline: its anchors (`Perl_NG`'s `^`/`$` are `\A`/`\Z`; `\z`, `\G`, `(?m)` lines), Unicode `\b`, case folds unravelled as Oniguruma unravels them, lookaround, backreferences, atomic groups, possessive and nested quantifiers, empty-loop checks, `\K`, `\R`, `\X`, conditionals
- [x] T-041 (P-072) jq's `f_match` in the engine as `_match_impl/3`: flags as Oniguruma options (`m` lets `.` match a newline, `l` finds the longest, `n` finds no empty match), offsets in code points, the step past an empty match; jq 1.8.1's definitions of `match`, `test`, `capture`, `scan`, `splits`, `split`, `sub`, `gsub`
- [x] T-042 (P-072) The shim's regex repairs off on the native engine; `regex-bites` removed from the engine crates
- [x] T-043 (P-071) jq's `onig.test` and `manonig.test` at 100% on the native engine, a probe corpus measured against jq 1.8.1 in the differential suite, and a benchmark against the engine it replaces
- [ ] T-044 (P-071) What `pathfinder-regex` rejects or approximates where jq's Oniguruma does more: subexpression calls (`\g<n>`, `(?&name)`, `(?R)`), the absent operator `(?~…)` and callouts (`(*FAIL)`, `(?{…})`) are refused with an error of Pathfinder's own; a backreference's nest level (`\k<n+1>`) matters only with calls; the capture-aware empty check and the retry limit are Oniguruma's since T-087 (optional)

## M23 — Numbers and the remaining gaps

- [x] T-037 (P-070) A program with a `module` directive takes the syntax rewrites: Pathfinder's parser rejects the directive, so `module {}; .5` reaches jaq's parser unrewritten and fails there, on both engines (measured: jq prints `0.5`)
- [x] T-036 (P-073) A literal prints as jq's decNumber prints it: `1.` is `1`, `1.0` stays `1.0` (measured: `[.5, 1., 1.e2, 00012]` is `[0.5,1,1E+2,12]` in jq, `1.` here); the input reader takes `1.`, `.5`, `-.5`, `1.e3` as jq's does, and a negated zero literal is `0`
- [x] T-045 (P-074) `input` past the last input raises `"break"`, as jq's `f_input` does, so `try input catch .` is `"break"` and an uncaught one exits 5
- [x] T-046 (P-074) jq's time builtins on the native engine are its C functions on glibc 2.39, the C library its release binary links (`pathfinder-std/src/ctime.rs`): `timegm`/`mktime` normalising fields as `__mktime_internal` does, `gmtime`/`localtime` with years past 9999, `strftime` and `strptime` transcribed from glibc with their flags, widths, `E`/`O` modifiers and copied conversions, jq's sentinels and messages; `todate`/`fromdate` are jq's definitions; the shim's time repairs are off on the native engine
- [x] T-047 (P-074) `tools/time-diff.py` runs random time calls through jq 1.8.1 and the shim under four zones; 0 differences in 100 000 cases, outside the two documented ones (glibc's daylight saving overflow past year 5 881 600, jq's abort in `strflocaltime`)

## M24 — Release

- [x] T-048 (P-078) One engine at run time: no `exec`, spawn or jaq lookup; `translate::plan` builds the engine's run options alone; `PATHFINDER_ENGINE` other than `native` exits 2; `--version`, `--explain`, `--describe` report the one engine
- [x] T-049 (P-078) The jaq engine's rewrites and prelude gone: only the update of several paths (`_pf_modify`), unknown formats, `?//` and the syntax rewrites for jaq's parser remain; `src/regex.rs` removed
- [x] T-050 (P-078) `packaging/jaq/` and its patches removed; the Nix package builds one binary; `pathfinder-jaq` a library only; CI one suites job; one conformance ratchet, `FLOOR` (820)
- [x] T-051 `mjq`, a short name for `pathfinder`, installed by the Nix, Guix and Arch packages and `make install`
- [x] T-052 (P-080) README, AGENTS.md, SKILL.md, the Texinfo manual, `crates/UPSTREAM.md` and `doc/DIVERGENCES.md` describe one engine; every divergence re-measured
- [x] T-053 (P-079) Benchmarks against jq 1.8.1 and jaq 3.1.2 recorded in `doc/DIVERGENCES.md`
- [x] T-054 (P-079) 24 h of fuzzing clean, all four targets: `regex` from 2026-10-31T04:11Z, `syntax` from 14:24Z (after T-057, T-058) and `jqargs` from 15:02Z ran clean; `engine` ran 24 h from 2026-11-10T10:57Z on T-059, T-062 and T-063 (no panic; its findings are T-064–T-069); the run on them from 2026-11-11T22:10Z stopped after 18.1 h when the host was suspended (no panic; its one finding is T-070); on T-070 (221c0c2) 8.1 h were counted across interruptions, each segment resuming the saved corpus on the same build and time the host was suspended left out (4.0 h from 2026-11-16T04:16Z, 0.6 h and 3.4 h from 2026-11-24), before its findings gave T-071; on T-071 the count started again (2026-11-26T09:57Z) and stopped at T-072 and T-073 the same day; on them (42e3e05) `engine` ran 24 h from 2026-11-26T10:44Z, awake throughout (no panic; its findings are T-074 and T-075); on those (e6474f2) `engine` ran 24 h from 2026-11-28T19:11Z, awake throughout (its finding is T-077); on P-082 (014469f) `engine` ran 24 h from 2026-11-30T00:08Z, awake throughout (its findings are T-084, which led to T-085, T-086 and T-087); on them (2e618b8) `engine` ran 24 h from 2026-12-01T05:27Z, awake throughout, clean: no panic (its three crashes are the watchdog's kills of stalled jobs), and of its 52 timeouts, slow units and out-of-memory stops none is Pathfinder's (each agrees with jq, is as slow or slower in jq, or differs only by the environment or by a NUL byte, T-068)
- [x] T-055 (P-081) Version 0.2.0
- [x] T-056 (P-081) Bravais on Pathfinder 0.2.0 (`nix flake update pathfinder`), then the `v0.2.0` tag
- [x] T-057 (P-079, fuzzing) `range/1` and `range/2` take only numbers, as jq's `RANGE` opcode: `range("")` counted up for ever; a NaN bound counts for ever, as in jq; `transpose` is jq's definition
- [x] T-058 (P-079, fuzzing) The body of a `?//` chain is written once, as a definition: pasted into each alternative it grew threefold per link (12 links, 2 GB)
- [x] T-059 (P-079, fuzzing) A string's slice bound in (-1, 0) is its end, as in jq: `"abcd"[:-0.99]` was `""` (an overflow, a panic in a checked build)
- [ ] T-060 Number literals compared as decimals, as jq compares two literals: `1e-400 == 0` is `false` in jq (`doc/DIVERGENCES.md`) (optional)
- [ ] T-061 A value keeps its path while it is the same value, as in jq: `path(limit(2; .[]))`, `. as $x | path($x)` (optional)
- [x] T-062 (P-079, fuzzing) A literal is finalized in jq's decNumber context before it is printed: an exponent past `emax` is an infinity (`1.7976931348623157e+308`), a zero's exponent is clamped, a literal below Etiny rounds half-up to it; an exponent near `i64::MAX` overflowed (a panic in a checked build)
- [x] T-063 (P-079, fuzzing) `=`, `|=` and `op=` update the paths found in the input, as jq's `_assign` and `_modify`, deletions at the end; `walk` is jq's definition: `recurse = ./.` walked what it wrote and overflowed the stack, `[1] | .. = [[2]]` was `[[2]]`, `(try .a catch .b) |= 1` failed
- [x] T-064 (P-079, fuzzing) A chain's subscripts run outside it, the last outermost, the term inside them once per combination, as jq's `gen_subexp`: `[[1,2],[3,4]] | [.[0,1][0,1]]` was `[1,2,3,4]` (jq: `[1,3,2,4]`), and `path`, `del` and updates followed
- [x] T-065 (P-079, fuzzing) `null` indexed by `null`, a boolean or an array is an error, as jq's `jv_get`: `[.[null, range(6;1;null)]?]` ran for ever where jq stops at the error; a slice's path has both keys (`{"start":5,"end":null}`), which `delpaths` requires
- [x] T-066 (P-079, fuzzing) An update target with `?` finds its paths in the input first (`_assign`, `_modify`): `null | (.[:4,true]?) = [1]` skipped the bad slice and ran for ever on the fuzzer's chain; a slice of `null` set checks its bounds first, a string slice's update fails as jq's (bounds, `f`, then `Cannot update string slices` or `Cannot delete fields from string`)
- [x] T-067 (P-079, fuzzing) A class takes a ctype's ranges in one merge: `[\w` repeated 1000 times took 1.1 s (jq 0.05 s), every range inserted by rebuilding the list
- [x] T-069 (P-079, fuzzing) A pattern of more than 32 767 groups is `too many captures`, as Oniguruma's `scan_env_add_mem_entry`
- [x] T-070 (P-079, fuzzing) A repeated string may be up to `INT_MAX` − 1 bytes, as jq's `jv_string_repeat`: `"abc" * 715827882` (2 147 483 646 bytes) was `Repeat string result too long`, the limit 8 bytes short
- [x] T-071 (P-079, fuzzing) Text that is not UTF-8 becomes U+FFFD as jq makes a string of it (`jv_string_sized`): a JSON string once whole, raw input one `fgets` chunk at a time (a character split across chunks is two), arguments, `--rawfile`, the environment and `input_filename`; `"\xf0"` printed the raw byte and `explode` gave `-240`, `-R` dropped a `\r` before a newline, and a variable in the environment that is not UTF-8 aborted every run
- [x] T-072 (P-079, fuzzing) `combinations` is jq 1.8.1's definition: `combinations(n)` takes `range` over every output of `n` at once (`[1,2] | [combinations(1,2)]` was six results, jq's eight; `combinations(empty)` was `[]`, jq's `[[]]`; `combinations(null)` is jq's range error) and `combinations` indexes its input by number (`{"a":[1]} | combinations` is jq's error); about 8× slower than jaq's `reduce`, still twice as fast as jq
- [x] T-073 (P-079, fuzzing) A value in an error message is written no further than the 15 bytes jq's `jv_dump_string_trunc` keeps: `("1" * 300000000) - 1` peaked at 900 MB (jq 1.8.1: the string's 300 MB), and under a 4 GB limit a 1.1 GB string aborted where jq reports the error
- [x] T-074 (P-079, fuzzing) An update through an object slices only with both `start` and `end`, as jq's `parse_slice`, and that error comes before any other, since jq's `jv_setpath` reads each step before it writes: `[1,2,3] | .[{}] = [9]` was `[9]`, jq's `Array/string slice indices must be integers`; a chain of `[env, …]` subscripts assigned on `[]` took 52 s or ran out of memory where jq stops in 7 ms
- [x] T-075 (P-079, fuzzing) A character class adds a range out of order in place (two binary searches and a splice), not by rebuilding its list: a 69 KB `(?i)` pattern took 19 s to reject, jq 0.8 s; it now takes 0.4 s
- [x] T-076 (P-082) `tools/math-diff.py`: random calls of every math builtin jq 1.8.1 defines, through jq and the shim, also with FMA masked (`--no-fma`, `GLIBC_TUNABLES`)
- [x] T-077 (P-082, fuzzing) `gamma` is glibc's, `lgamma`: it was `tgamma` (`-12 | gamma` was `null`, jq `1.7976931348623157e+308`)
- [x] T-078 (P-082) `floor`, `ceil`, `round`, `trunc`, `rint` and `nearbyint` answer a double, as jq's C functions: a negative zero is kept, `-1e70 | ceil` is `-1e+70` (it was 71 digits), `nearbyint` rounds half to even (it rounded half away)
- [x] T-079 (P-082) A double prints with `dtoa`'s tie rule: of two shortest spellings equally near, the even last digit (`776279296613980.25` is `776279296613980.2`; it was `.3`)
- [x] T-080 (P-082) jq's C glue: an argument converted to C's `int` or `long` as x86-64 converts it (out of range or NaN is the minimum), and glibc's `significand`, `scalb`, `scalbln`, `ldexp`, `drem`, `frexp`, `modf` and `lgamma_r` (which closes its divergence)
- [x] T-081 (P-082) glibc 2.39's libm in Rust (`crates/pathfinder-libm`), replacing the `libm` crate: Sun's fdlibm functions as glibc keeps them, Arm's `exp`/`log`/`pow` family, IBM's `sin`/`cos`/`tan`/`asin`/`acos`/`atan`/`atan2`, glibc's own `tgamma`, `lgamma` below -2, Bessel functions, `erf`, `hypot`, `cbrt`; tables written by `tools/glibc-libm-tables.py` from glibc's tarball
- [x] T-082 (P-082) glibc's FMA builds: on a processor with FMA and AVX2 the functions glibc builds with `-mfma -mavx2` fuse where GCC fused them, chosen once as glibc's ifunc chooses; `GLIBC_TUNABLES`'s `glibc.cpu.hwcaps` masks are read as glibc reads them
- [x] T-083 (P-082) `tools/math-diff.py` finds no difference, with and without FMA: 0 of 200 000 random calls per builtin, all 61
- [x] T-084 (P-082, fuzzing) `exp2` below -928 and `pow` with a negative argument no longer overflow in a debug build: glibc doubles a word as an unsigned integer to drop its sign and lets it wrap, and the port wrote `2 *` (release builds wrapped, their answers were right)
- [x] T-085 (P-082) IBM's `acos` for 0.96875 <= |x| < 1 in the FMA build: GCC hoists `(y + cc) * p`, computed in both arms of the sign test, and fuses it in neither (`0.9707939023124269 | acos` differed in the last bit; found by `tools/math-diff.py` on the debug build)
- [x] T-086 (fuzzing) An update of several paths is the engine's, as jq's `_modify`: a subscript with several values but no comma deleted one path at a time (`[1,2,3] | .[range(2)] |= empty` was `[2]`, jq `[3]`), and a comma, sent through `_pf_modify` (jq's `_modify` in jq), kept every round's value alive in a `reduce` (`[range(100000)] | reduce range(1000) as $_ (.; .[0,1] |= 1)` took 3.4 GB, now 24 MB); `_pf_modify` and the comma rewrite are gone
- [x] T-087 (fuzzing) `retry-limit-in-match over` comes where jq's does: the search tries the starts Oniguruma's optimizer leaves (`set_optimize_info_from_tree`, `search_in_range`; `crates/pathfinder-regex/src/opt.rs`), a repeat compiles to Oniguruma's shapes (`ANYCHAR_STAR` and its peek, `PUSH_OR_JUMP_EXACT1`, `PUSH_IF_PEEK_NEXT`, a possessive repeat's push and pop) with tuning's `tune_next` everywhere and adjacent strings joined, an empty iteration is judged by its captures where Oniguruma's is (`EMPTY_CHECK_END_MEMST`), and the counting is `++n >= limit` with the last pop counted (`.*{3}*{{|` on ten characters gave up after 81 000 backtracks, jq's after 5 785 881); `tools/regex-retry-diff.py` finds no difference in 40 000 random searches at limits from 1 to 10 000 000, captures included
- [x] T-088 A pattern is compiled once per thread (the last eight kept) and compiling is leaner (the optimizer's map a bitset, its strings inline; classes compared a word at a time): `test` over 100 000 short strings was 725 ms after T-087 (jq 1.8.1: 494), now 438, and `match(…; "g")` 215 (jq: 445); 24 h of engine fuzzing on it (`a4f1b3f`, 2026-12-08) found no crash, and none of its 69 timeouts, out-of-memory and slow inputs is a fault of this change
- [x] T-089 (fuzzing) The optimizer's distance wraps as C's unsigned `OnigLen` does: a backreference to a group holding `(?<!)` has an infinite least length and a finite most, and `distance_value`'s `max - min` panicked in a checked build (release builds wrapped, so 0.2.0 answers right); found by the engine fuzzer on #27's build
- [x] T-090 (Standard §3.2.2) Overflow checks cannot be off unseen: every crate's `tests/overflow_checks.rs` canary fails a build without them (a `RUSTFLAGS` with `-C opt-level`, which hid T-084 locally, or a plain `cargo test --release`), and CI runs every suite once more in release with `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true` (`make test-release`)
- [x] T-091 (fuzzing) Indexing with a long string key does not copy it: `Cannot index number with string` shows the key only under 30 bytes, and the whole key was copied to measure it, so `0[<2 GB string>]` peaked at 3.9 GB (jq 1.8.1: 2.0 GB); now 2.0 GB, and a 30-byte limit is read off the bytes; found by the engine fuzzer on #27's build
- [x] T-092 (fuzzing) A capture group's least and greatest length are kept from their first measure, as Oniguruma keeps them (`FIXED_MIN`/`FIXED_MAX`, a group then open counting as nothing), shared by tuning, the optimizer and the compiler, the optimizer first: measured afresh for every backreference, through the groups it names, `(\2\1?(\5\3%\7)e)` × 1 600 took 0.95 s to compile (jq: 20 ms; now 47 ms), and the optimizer's distances were not Oniguruma's for one pattern in ten with nested backreferences (214 of 2 127; 94 of 9 000 such searches gave up or captured differently); now none in 21 000 patterns and 9 000 searches; found by the engine fuzzer on #27's build
- [x] T-093 (fuzzing) An assignment in a path expression is jq's: `=` is `_assign`, a `reduce` over the target's paths, so a target with none leaves `.` with its path (`0 | del(.[2]? = 1)` was an error, jq's is `null`), and `|=`, `op=` and `//=` fail as `_modify` does, at element 0 of `[., []]` (`Invalid path expression near attempt to access element 0 of [{"a":1},[]]`, where Pathfinder said `with result {"a":1}`); found by the engine fuzzer on `a4f1b3f`
- [x] T-094 (fuzzing) A chain's subscript raises its error before the subscripts inside it run, as jq's loop does: `"s" | .[empty][.b]` fails at `.b` (`Cannot index string with string "b"`), where Pathfinder built only the full combinations, found none and yielded nothing; also in `del`, `|=` and a slice's first bound (`.[error("a"):empty]`); found by the engine fuzzer on `82535ce`
- [x] T-095 `paths(f)` is jq 1.8.1's `path(..|select(f))|select(length > 0)`: `f` runs on the input itself too, so `"s" | [paths(error("x"))]` fails as jq's does (Pathfinder skipped the input first and gave `[]`); found while fixing T-094
- [x] T-096 Version 1.8.1, jq's version from now on (it would have been 0.2.1): T-088 to T-095 and the release profile's overflow checks, after 24 h of engine fuzzing clean on `938a734` (2026-12-11T09:00Z to 2026-12-12T09:04Z; its 91 slow inputs compared with jq 1.8.1, no finding)
- [ ] T-068 NUL bytes in the input read as jq reads them: a chunk with no newline cut at its first NUL (`strlen` after `fgets`), a number token read up to a NUL (`1\0` is `1`) (`doc/DIVERGENCES.md`) (optional)

## Standing

- [ ] T-020 Review jaq's releases after the import quarterly; port fixes by hand, never send anything upstream (§6.4)
- [ ] T-021 Keep `doc/DIVERGENCES.md` true at every milestone; a closed divergence moves to the repaired table with its measurement
