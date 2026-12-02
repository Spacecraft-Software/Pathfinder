<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# Divergences

Where Pathfinder does not behave as jq 1.8.1, and why.

Everything here was measured against **jq 1.8.1's release binary** (the
declared baseline; see `AGENTS.md` for how to fetch it), not inferred. What
Pathfinder *does* reproduce is not listed: the differential suite
(`crates/pathfinder/tests/differential.rs`) asserts byte-for-byte agreement
with jq on 1 239 invocations, stdout and exit status, and a part of it stderr
too; jq's own test suite passes 820 of 820.

Until 0.2.0 Pathfinder could also run on a jaq binary (`PATHFINDER_ENGINE=jaq`),
and most of this document described repairing jaq. That engine is gone; the
engine Pathfinder runs is its own, in process, and the repairs became the
engine's behaviour. `PATHFINDER_ENGINE` set to anything but `native` now
exits 2.

## Refused, by name

Pathfinder refuses these with a diagnostic naming the construct (exit 2),
rather than answering differently.

- **`--stream` / `--stream-errors`.** The engine has no streaming parser yet
  (PLAN P-075). For a filter that only needs the events, `tostream` is
  semantically equivalent; it reads the whole input first.
- **`modulemeta`, `get_search_list`, `get_jq_origin`, `get_prog_origin`.** The
  module system exposes no introspection.
- **Oniguruma's subexpression calls (`\g<n>`, `(?&name)`, `(?R)`), absent
  operator (`(?~…)`) and callouts (`(*FAIL)`, `(?{…})`)**, which jq's
  Oniguruma accepts: `pathfinder-regex` refuses them at compile time with
  `Regex failure: subexpression calls, absent groups and callouts are not
  supported` (TODO T-044).

## Paths and updates

- **A value's path.** jq keeps a value's path while it is the *same* value, so
  `. as $x | path($x)` is `[]`; here it is `Invalid path expression with
  result 1`. `limit` is defined with `foreach … as $item (…; …; $item)`, so
  `path(limit(2; .[]))` and `limit(2; .[]) |= f` fail here the same way
  (TODO T-061).
- **A path through `?//`.** `path(.[] as [$a] ?// $a | .)` is `[]` for each
  element in jq; here it fails with `Invalid path expression with result …`,
  because the alternatives are tried with `try … catch`.
- **`break` inside a `?//` alternative.** jq treats it as an error and tries the
  next alternative: `[label $o | .[] as [$a] ?// $a | if $a == 1 then break $o
  else $a end]` on `[[1],2]` is `[[1],2]` in jq and `[]` here.

## Numbers

- **Comparing literals beyond a double's range.** jq compares two number
  literals as decimals, so `1e-400 == 0` is `false`, `1e-400 < 2e-400` is
  `true` and `[1e-400, 0] | unique` is `[0,1E-400]`. Pathfinder compares them
  as doubles, where both are `0`: `true`, `false`, `[1E-400]`. A literal
  still prints as jq prints it, and arithmetic (`1e-400 + 0 == 0`) agrees
  (TODO T-060).

## Mathematics

The math builtins are glibc 2.39's libm in Rust (P-082), measured with
`tools/math-diff.py`: 0 of 200 000 random calls per builtin differ from
jq 1.8.1, on a processor with FMA and AVX2 and with them masked
(`GLIBC_TUNABLES=glibc.cpu.hwcaps=-AVX2,-FMA`). jq's last digit depends on
the processor, as glibc picks an FMA build of `exp`, `log`, `pow`, `sin`
and their kin where it can; Pathfinder makes the same choice, so the two
agree on the machine both run on. Two kinds of machine are not covered:

- **AMD processors with FMA4 and no AVX2** (Bulldozer). glibc runs a third
  build there; Pathfinder answers as glibc's SSE2 build.
- **Other architectures.** jq's x86-64 binary is the baseline; elsewhere
  Pathfinder answers as that binary does without FMA, where a jq built
  for that architecture may differ in the last bit.

## Input and output

- **stdout and stderr in one file.** jq writes its outputs in blocks, the
  engine per value, so when both streams go to the same file their lines
  interleave differently (`1 2 | ., debug`, a parse error after the first
  value). Each stream on its own is jq's.
- **NUL bytes in the input.** jq reads with `fgets` and takes a chunk with no
  newline as a C string, so a NUL drops the rest of it (`"ab\0cd"` is
  `Unfinished string at EOF … column 3`, `"a"\0` is just `"a"`); and it reads
  a number token as a C string too, so `1\0` is `1` and `[1\0,2]` is `[1,2]`.
  Pathfinder reads every byte: a NUL outside a string is an invalid literal,
  and the error's wording or column can differ. A NUL inside a string is
  jq's `Invalid string: control characters …` in both, once a newline
  follows it (TODO T-068). Found by fuzzing.
- **`--seq` input.** The input's RS separators are stripped before the reader
  sees them, so jq's `ignoring parse error: …` and `Truncated value` messages
  are not given; a malformed text is a plain parse error. With a missing file
  among several under `--seq`, both report the file; jq then also reports a
  parse error and prints none of the other files' values.
- **Several bad `--argjson`, `--jsonargs`, `--slurpfile` or `--rawfile`
  arguments.** The first one reported can differ: jq checks them in argv
  order, the engine by kind.

## Dates and times

The time builtins are glibc 2.39's code in Rust (M23), measured with
`tools/time-diff.py`: 0 of 100 000 random calls differ from jq under `UTC`,
`Asia/Kolkata`, `America/New_York` and `Europe/Berlin`. Two places do not
follow jq, deliberately:

| Case | jq 1.8.1 | Pathfinder |
|---|---|---|
| A local time past about year 5 881 600 (`1e15 \| localtime` in New York) | glibc's daylight saving rule overflows an `int` and stops applying | the zone's rule goes on applying |
| `strflocaltime` of a number `localtime` cannot convert (`1e17`) | aborts on an assertion, exit 134 | `localtime`'s error, `error converting number of seconds since epoch to datetime`, exit 5 |

The locale is C, as on a host without glibc's locale files, where jq's static
binary finds no other: `%c` is `Thu Mar  5 23:53:41 2015` whatever `LANG`
says.

## A jq bug not reproduced

jq 1.8.1's `@urid` turns every non-ASCII character of its input into U+FFFD
(`"é%41" | @urid` is `"��A"`), a bug jq 1.8.2 fixed (`"éA"`). Pathfinder
follows 1.8.2.

## Names that are *not* defined, deliberately

`leaf_paths`, `ascii`, `isvalid`, `toarray`, `ANY`, `ALL`, `GROUP_BY`,
`UNIQUE_BY`, `@base32`, `@base32d`.

These are **absent from jq 1.8.1** (several existed in jq 1.6 and were removed
since). Defining them would make Pathfinder accept filters that real jq
rejects, so a script that worked here would break on the next machine. That is
the worst failure mode a compatible jq can have, and it is worse than the
missing name. If you need them, define them in your filter.

## Performance

Not a divergence, but recorded with them (PLAN P-079). Measured 2026-12-02
on the dev host (Intel Core i7-8665U, a laptop) with `hyperfine -N -w 1
-r 5`, mean wall time, the three binaries run in turn on each case: jq
1.8.1's release binary, Pathfinder 0.2.0 (`893e1b9`, `cargo build
--release`), and a stock jaq 3.1.2 for reference. Inputs: a 30 MB document
of 100 000 objects (`doc`), the same as 30 MB of JSON lines (`lines`) and a
4 MB document (`small`), all from `bench/gen`; 100 000 short strings, half
of them a word and a number; and a 120 KB text of common words. Every
Pathfinder output was byte-identical to jq's; a † marks a jaq output that
was not.

| Workload | jq 1.8.1 | Pathfinder | jaq 3.1.2 |
|---|---:|---:|---:|
| `-c .` on `doc` | 1582 ms | 1069 ms | 946 ms |
| `select(.active) \| .id` on `lines` | 680 ms | 830 ms | 746 ms |
| `reduce range(3000000) as $i (0; . + $i)` | 805 ms | 720 ms | 807 ms |
| `.items \| group_by(.user)` on `small` | 259 ms | 171 ms | 154 ms |
| `.items[].score \|= . * 2` on `small` | 288 ms | 146 ms | 127 ms † |
| `[.[] \| select(test("^[a-z]+[0-9]+$"))]` on the strings | 473 ms | 725 ms | 538 ms |
| `[.[] \| match("[a-z]+[0-9]{2}"; "g")] \| length` on the strings | 442 ms | 458 ms | 411 ms |
| `gsub("a"; "b")` on the text | 25 026 ms | 326 ms | 589 ms |
| `[range(300000) \| todate]` | 508 ms | 348 ms | 108 ms |
| `[range(1; 1000001) \| sin + log + pow(.; 0.5)] \| add` | 954 ms | 1070 ms | 1058 ms |
| `reduce range(300) as $_ ([range(100000)]; .[0,1] \|= 1) \| length` | 127 ms | 236 ms | 280 ms |
| a `capture` giving up after 10 000 000 backtracks | 508 ms | 930 ms | 2 ms † |
| `-n 1` (process start) | 1 ms | 2 ms | 2 ms |

Pathfinder is faster than jq on reading and printing a document, on
`reduce`, sorting and grouping, updates of one path, global regex
substitution and `todate`, and slower on these:

- **`test` and `match` over many short strings** (1.53× and 1.04× jq):
  the engine compiles the pattern on every call, as jq does, and Oniguruma's
  optimizer (T-087) made compiling dearer. PR #27 keeps compiled patterns
  and makes compiling leaner (438 ms and 215 ms, both faster than jq); it
  changes the engine, so it waits for its own 24 h fuzz run and 0.2.1.
- **Reading 30 MB of JSON lines** (1.22×). An A/B run on the same session
  measured 0.2.0 and October's build alike (917 ms both); jq's figure
  moves between sessions on this host (816 ms on 2026-10-31).
- **An update of several paths, repeated** (1.86×): each update copies the
  array once, as jq's `_modify` does, and finds its paths before writing
  them (T-086). It used 3.4 GB here before T-086.
- **A search that gives up at the retry limit** (1.83×): each of the
  10 000 000 backtracks costs more than in Oniguruma's C. jaq has no retry
  limit and answers otherwise.
- **The math builtins** (1.12×): glibc's libm transcribed (P-082), in
  Rust rather than glibc's C.
- **Process start** (about 1 ms more): the engine's definitions are
  compiled on each run.

jq's global regex filters are quadratic (its `f_match` counts every offset
from the start of the string); Pathfinder's give the same answers in
linear time. jaq's faster `todate` is not jq's: it formats with `jiff`,
which Pathfinder replaced with glibc's code to answer as jq does.
