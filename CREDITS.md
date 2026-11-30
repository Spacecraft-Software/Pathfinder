<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# CREDITS

Pathfinder exists to stand in for two programs it did not write, and it is
built directly on their observable behaviour, and on the regular expression
library one of them runs. Standard §15.3 asks for this
acknowledgement to be explicit rather than left to SPDX metadata.

## jq — Stephen Dolan and contributors

<https://github.com/jqlang/jq> · MIT

Pathfinder reproduces jq's command-line grammar, its option semantics, its exit
codes, and its diagnostic wording. The argument-parsing rules in
`crates/pathfinder/src/jqargs.rs` are transcribed from jq's `src/main.c` (`isoptish`, `isoption`,
and the option loop), and `crates/pathfinder/src/embed/jq-help.txt` is jq 1.8.1's `--help` output
reproduced verbatim so that `jq --help` through the shim answers exactly as jq
does. The polyfill definitions in `crates/pathfinder/src/prelude.rs` are taken from jq's
`src/builtin.jq`, adapted only where jaq's semantics required it — each such
adaptation is noted at the definition.

`crates/pathfinder/tests/jq-suite/` vendors jq 1.8.1's own test files (`jq.test`, `man.test`,
the regex, base64 and URI suites) unchanged. They are the conformance measure:
written by jq's maintainers, they judge Pathfinder by a standard its author did
not choose.

The behavioural baseline is **jq 1.8.1**. Every golden value in the compat
corpus was produced by running that version.

## jaq — Michael Färber and contributors

<https://github.com/01mf02/jaq> · MIT

jaq's engine is the one Pathfinder evaluates with: in process, from the
engine crates below, or as the jaq binary Pathfinder can still hand off to. The
divergences recorded in `doc/DIVERGENCES.md` are observations about jaq's
behaviour, not criticisms of it — jaq does not claim byte-compatibility with
jq, and several of its choices (strict arithmetic, no auto-vivification) are
defensible on their own terms.

`packaging/jaq/` carries fifteen patches to jaq 3.1.1's own source, applied
when the Nix package builds the engine it pins. Among them: number output in
jq's format, jq's double-precision arithmetic above 2^53, jq's spellings of
NaN and infinity in input, a leading byte-order mark, jq's string repetition, object keys, `%`,
`halt_error`, path errors, and jq's wording and locations for uncaught and
parse errors. They are derived from jaq's code: the jaq text they carry keeps
its MIT licence (Standard §4.2), and Pathfinder's changes are offered under
GPL-3.0-or-later or MIT. They are carried in-tree rather than sent upstream (§6.4):
they make jaq behave like jq, which is Pathfinder's goal and not necessarily
jaq's.

### The engine crates

From M18 on, Pathfinder's engine is a hard fork of jaq. `crates/pathfinder-core`,
`crates/pathfinder-std`, `crates/pathfinder-json`, `crates/pathfinder-fmts`,
`crates/pathfinder-all` and `crates/pathfinder-jaq` are jaq 3.1.1's
`jaq-core`, `jaq-std`, `jaq-json`, `jaq-fmts`, `jaq-all` and `jaq` (upstream tag
`v3.1.1`, commit `c866e70303b5dbc37d83a0b0cbacf10e90af9c8c`), with the library
hunks of the patches above applied. The interpreter, the standard library, the JSON value type and
its reader and writer are jaq's work: the compiler from jq syntax to jaq's
filter representation, the lazy evaluation of paths and updates, and the
definitions in the `.jq` files all come from it. `crates/UPSTREAM.md` records
the import base, its hash, and every change since.

The imported files keep jaq's MIT licence and its copyright statement,
"Michael Färber" as the crates' `authors` field gives it, in `REUSE.toml`;
jaq ships no per-file headers and no copyright line in its `LICENSE-MIT`, so
the licence text is the one in `LICENSES/MIT.txt`. Pathfinder's changes to
them are offered under GPL-3.0-or-later or MIT (`crates/UPSTREAM.md`), so
each file stays usable under MIT as a whole. Fixes from later jaq
releases are ported by hand; nothing goes back upstream (§6.4).

## Oniguruma — K.Kosako

<https://github.com/kkos/oniguruma> · BSD-2-Clause

jq 1.8.1 matches regular expressions with the Oniguruma 6.9.10 its release
tarball vendors, and `crates/pathfinder-regex` is that library in Rust for
the one configuration jq compiles with (`ONIG_SYNTAX_PERL_NG`, UTF-8). Its
parser, tuning, compiler and matcher are transcribed from `regparse.c`,
`regcomp.c` and `regexec.c`, keeping their function names and control flow,
and its messages are `regerror.c`'s, so that a pattern behaves in Pathfinder
exactly as it does in jq, quirks included. Its Unicode tables are
Oniguruma's own data, carried over by `tools/onig-tables.py`. What is taken
from Oniguruma keeps its BSD-2-Clause licence and K.Kosako's copyright notice
(Standard §4.2); Pathfinder's own text in those files is offered under
GPL-3.0-or-later or MIT.

## The GNU C Library — Free Software Foundation

<https://www.gnu.org/software/libc/> · LGPL-2.1-or-later

jq's time builtins are thin wrappers over the C library, and its release
binary links glibc 2.39 statically, so what `strftime`, `strptime`,
`mktime` and `gmtime` answer in jq is what glibc's code does.
`crates/pathfinder-std/src/ctime.rs` transcribes that release's
`time/strftime_l.c`, `time/strptime_l.c` and `time/mktime.c` into Rust,
keeping their function names, their order of checks and their quirks, so
that a date behaves in Pathfinder as it does in jq. What is taken from glibc
keeps its LGPL-2.1-or-later licence and the Free Software Foundation's
copyright notice (Standard §4.2); jq's own helpers in the file stay MIT, and
Pathfinder's text is offered under GPL-3.0-or-later or MIT.

jq's math builtins call glibc's libm in the same way, so `crates/pathfinder-libm`
transcribes that release's `sysdeps/ieee754/dbl-64` (and, where x86-64's
glibc takes them from elsewhere, `ldbl-96` and the x86-64 multiarch
builds): Arm's `exp`, `log` and `pow` contributed to glibc, IBM's Accurate
Mathematical Library (`sin`, `cos`, `tan`, `asin`, `acos`, `atan`,
`atan2`), glibc's own `tgamma`, `lgamma` below -2, `cbrt` and `hypot`, and
the tables `tools/glibc-libm-tables.py` writes from glibc's sources. That
text keeps its LGPL-2.1-or-later licence and the Free Software Foundation's
notice.

## fdlibm — Sun Microsystems

SunPro notice: "Developed at SunPro, a Sun Microsystems, Inc. business.
Permission to use, copy, modify, and distribute this software is freely
granted, provided that this notice is preserved."

Most of glibc's double functions are Sun's fdlibm (1993) as glibc keeps
them: `expm1`, `log1p`, `log10`, the hyperbolic functions and their
inverses, `erf`, `erfc`, the Bessel functions, `lgamma` and the exact
helpers. `crates/pathfinder-libm` keeps Sun's notice on each file that
transcribes them and on the generated tables, and `LICENSES/SunPro.txt`.

---

*--- Forged in Spacecraft Software ---*
