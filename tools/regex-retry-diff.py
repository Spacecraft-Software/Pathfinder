#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
"""Random regex searches through Oniguruma and the native engine, under
small retry limits, compared.

    tools/regex-retry-diff.py path/to/jq-1.8.1/vendor/oniguruma/src \\
        [--seed N] [--cases N] [--limits 1,2,3,...] [--show N] [--case P T F]

jq's `match` gives up with `retry-limit-in-match over` once one start of
a search has backtracked 10 000 000 times. Where it gives up depends on
how many backtracks each start takes, and so on everything Oniguruma does
to take fewer: its instruction shapes, its tuning, and the starts its
search tries. A search agreeing at every limit of a dense set takes as
many backtracks as Oniguruma's at each start it tries, which no
comparison of results can show. Each answer holds every group's range
too, so the captures are compared at every limit as well.

Oniguruma's side is tools/onig-retry.c, built here with the C compiler
against the sources given (the ones vendored in jq 1.8.1's tarball; get
it as tools/jq-tables.py says); the engine's is the `onig-retry` example
of crates/pathfinder-regex. Each runs every case of a batch in one
process. `--case` runs one case and prints both answers at every limit.
"""

import argparse
import os
import random
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# x86-64 Linux, as Oniguruma's `configure` writes it there.
CONFIG_H = """#define HAVE_ALLOCA 1
#define HAVE_ALLOCA_H 1
#define HAVE_INTTYPES_H 1
#define HAVE_STDINT_H 1
#define HAVE_STDLIB_H 1
#define HAVE_STRING_H 1
#define HAVE_STRINGS_H 1
#define HAVE_SYS_TYPES_H 1
#define HAVE_SYS_TIME_H 1
#define HAVE_SYS_TIMES_H 1
#define HAVE_UNISTD_H 1
#define PACKAGE_VERSION "6.9.10"
#define SIZEOF_INT 4
#define SIZEOF_LONG 8
#define SIZEOF_LONG_LONG 8
#define SIZEOF_VOIDP 8
#define STDC_HEADERS 1
"""

ONIG_SOURCES = [
    "regcomp.c", "regexec.c", "regparse.c", "regenc.c", "regerror.c", "regext.c",
    "regsyntax.c", "regtrav.c", "regversion.c", "st.c", "onig_init.c", "utf8.c",
    "unicode.c", "unicode_unfold_key.c", "unicode_fold1_key.c", "unicode_fold2_key.c",
    "unicode_fold3_key.c", "ascii.c",
]

# What backtracks: repeated and alternative pieces over few characters,
# literals after them, and the constructs Oniguruma's tuning looks at.
ATOMS = ["a", "b", "c", "ab", "ba", "aa", ".", "\\w", "\\d", "\\s", "[ab]", "[^a]", "[a-c]",
         "\\n", "é", "x", "{", "]", "4", "\\.", "^", "$", "\\A", "\\z", "\\b", "", "(?i:a)",
         "\\1"]
QUANTS = ["*", "+", "?", "*?", "+?", "??", "*+", "++", "{2}", "{1,3}", "{2,}", "{0,2}",
          "{3}", "{1,3}?", "{7}", "**", "*{2}", "{2}*", "{,3}"]
GROUPS = ["(", "(?:", "(?>", "(?=", "(?!", "(?<=", "(?<!", "(?<n>"]
TEXT = ["a", "a", "a", "b", "b", "c", "4", "x", "{", "]", ".", "\n", "é", " ", "ab"]
FLAGS = ["-", "-", "-", "i", "m", "l", "n", "x"]


def gen_pattern(r, depth=0):
    n = r.randint(1, 4)
    parts = []
    for _ in range(n):
        k = r.random()
        if k < 0.25 and depth < 3:
            body = gen_pattern(r, depth + 1)
            g = r.choice(GROUPS)
            if g in ("(?<=", "(?<!"):
                body = r.choice(["a", "b", "ab", "[ab]", "a|bc", "."])
            p = g + body + ")"
        elif k < 0.33 and depth < 3:
            p = "(?:" + "|".join(gen_pattern(r, depth + 1) for _ in range(r.randint(2, 3))) + ")"
        else:
            p = r.choice(ATOMS)
        if p and r.random() < 0.6:
            p += r.choice(QUANTS)
        parts.append(p)
    s = "".join(parts)
    if depth == 0 and r.random() < 0.2:
        s += "|" + gen_pattern(r, 1)
    return s


def gen_text(r):
    unit = "".join(r.choice(TEXT) for _ in range(r.randint(1, 3)))
    s = unit * r.randint(1, 8)
    if r.random() < 0.5:
        s += "".join(r.choice(TEXT) for _ in range(r.randint(0, 6)))
    return s[: r.randint(0, 24)]


def build(onig_src, work):
    with open(os.path.join(work, "config.h"), "w", encoding="utf-8") as f:
        f.write(CONFIG_H)
    exe = os.path.join(work, "onig-retry")
    srcs = [os.path.join(onig_src, s) for s in ONIG_SOURCES]
    subprocess.run(
        ["cc", "-O2", "-w", "-DHAVE_CONFIG_H", "-I", work, "-I", onig_src, "-o", exe,
         os.path.join(ROOT, "tools", "onig-retry.c"), *srcs],
        check=True,
    )
    subprocess.run(
        ["cargo", "build", "-q", "--release", "-p", "pathfinder-regex", "--example",
         "onig-retry"],
        check=True, cwd=ROOT,
    )
    return exe, os.path.join(ROOT, "target", "release", "examples", "onig-retry")


def run(exe, lines):
    out = subprocess.run([exe], input="".join(lines).encode(), capture_output=True,
                         check=True, timeout=3600).stdout.decode()
    return out.splitlines()


def line(pattern, text, flags, limit):
    return f"{pattern.encode().hex() or '-'} {text.encode().hex() or '-'} {flags} {limit}\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("onig_src")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--cases", type=int, default=2000)
    # The last is jq's own limit; `0` (none) would let a catastrophic case
    # run for ever on both sides.
    ap.add_argument("--limits", default="1,2,3,4,5,6,7,8,9,10,12,16,20,25,32,40,50,64,80,"
                                        "100,128,200,256,500,1000,2000,5000,10000000")
    ap.add_argument("--show", type=int, default=10)
    ap.add_argument("--case", nargs=3, metavar=("PATTERN", "TEXT", "FLAGS"))
    a = ap.parse_args()
    if "#define ONIGURUMA_VERSION_TEENY   10" not in open(
            os.path.join(a.onig_src, "oniguruma.h"), encoding="utf-8").read():
        sys.exit("expected the Oniguruma 6.9.10 vendored in jq 1.8.1's tarball")
    limits = [int(x) for x in a.limits.split(",")]
    with tempfile.TemporaryDirectory() as work:
        onig, ours = build(a.onig_src, work)
        if a.case:
            p, t, fl = a.case
            lines = [line(p, t, fl, lim) for lim in limits]
            for lim, x, y in zip(limits, run(onig, lines), run(ours, lines)):
                print(f"{lim:>6}  {'  ' if x == y else '!='}  onig: {x:<34} ours: {y}")
            return
        r = random.Random(a.seed)
        cases = []
        for _ in range(a.cases):
            cases.append((gen_pattern(r), gen_text(r), r.choice(FLAGS)))
        lines = [line(p, t, fl, lim) for p, t, fl in cases for lim in limits]
        xs, ys = run(onig, lines), run(ours, lines)
        bad = []
        for i, (p, t, fl) in enumerate(cases):
            got = list(zip(limits, xs[i * len(limits):(i + 1) * len(limits)],
                           ys[i * len(limits):(i + 1) * len(limits)]))
            diff = [(lim, x, y) for lim, x, y in got if x != y]
            if diff:
                bad.append((p, t, fl, diff))
        for p, t, fl, diff in bad[: a.show]:
            print(f"pattern {p!r} text {t!r} flags {fl}")
            for lim, x, y in diff[:3]:
                print(f"  limit {lim}: onig {x} | ours {y}")
        print(f"{len(bad)} of {len(cases)} cases differ")
        sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
