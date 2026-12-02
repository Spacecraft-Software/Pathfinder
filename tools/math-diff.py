#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
"""Random math builtin calls through jq 1.8.1 and the native engine, compared.

    tools/math-diff.py JQ SHIM [--seed N] [--cases N] [--fn NAME]... [--show N]

Every math builtin jq 1.8.1 defines (`src/libm.h`) gets
`--cases` random arguments: special values (zeros of both signs,
infinities, NaN), integers and halves, values near multiples of pi/2,
magnitudes from subnormal to the largest double, and random bit patterns.
Each function runs as one batch per side; a difference is counted per
function and the first `--show` are printed with both answers.

jq's answers depend on the CPU: glibc picks an FMA build of `sin`, `exp`,
`log` and others when the processor has FMA and AVX2. `--no-fma` runs both
sides with those features masked (`GLIBC_TUNABLES`, which the engine reads
as glibc does), for comparing glibc's SSE2 builds.
"""

import argparse
import json
import math
import os
import random
import struct
import subprocess
import sys

ONE = """acos acosh asin asinh atan atanh cbrt ceil cos cosh erf erfc exp exp10
exp2 expm1 fabs floor gamma j0 j1 lgamma log log10 log1p log2 logb nearbyint
rint round significand sin sinh sqrt tan tanh tgamma trunc y0 y1 frexp
modf lgamma_r""".split()
TWO = """atan2 copysign drem fdim fmax fmin fmod hypot jn ldexp nextafter
nexttoward pow remainder scalb scalbln yn""".split()
THREE = ["fma"]

# A value JSON cannot carry is sent as a string and made in jq.
DECODE = (
    'def n: if type == "string" then'
    ' (if . == "nan" then nan elif . == "inf" then infinite'
    ' elif . == "-inf" then -infinite else 1 / -infinite end) else . end;'
)

NO_FMA = "glibc.cpu.hwcaps=-AVX2,-FMA,-FMA4,-AVX"


def bits(r):
    return struct.unpack("<d", struct.pack("<Q", r.getrandbits(64)))[0]


def value(r):
    k = r.random()
    if k < 0.08:
        return r.choice(["nan", "inf", "-inf", "-0", 0, 1, -1, 0.5, -0.5, 2, -2,
                         5e-324, -5e-324, 2.2250738585072014e-308,
                         1.7976931348623157e+308, -1.7976931348623157e+308])
    if k < 0.2:
        return r.randint(-200, 200) / r.choice([1, 2, 4])
    if k < 0.3:
        return r.uniform(-10, 10)
    if k < 0.35:
        # Where exponentials overflow or go subnormal.
        return r.uniform(-750, 750)
    if k < 0.45:
        return r.randint(-40, 40) * math.pi / 2 + r.uniform(-1e-6, 1e-6)
    if k < 0.75:
        return r.choice([1, -1]) * 10 ** r.uniform(-320, 308)
    if k < 0.8:
        return r.uniform(-1.5, 1.5)
    if k < 0.87:
        # Near 1, where `log`, `log2` and `pow` take their own paths.
        return 1 + r.uniform(-0.1, 0.1) * 10 ** r.uniform(-8, 0)
    v = bits(r)
    return "nan" if v != v else ("inf" if v == math.inf else ("-inf" if v == -math.inf else v))


def args(r, fn):
    if fn in ("jn", "yn"):
        return [r.choice([0, 1, 2, 3, -1, -2, 5, 10, 50, r.randint(-300, 300)]), value(r)]
    if fn in ("ldexp", "scalbln", "scalb") and r.random() < 0.6:
        return [value(r), r.randint(-1100, 1100)]
    n = 1 if fn in ONE else 2 if fn in TWO else 3
    return [value(r) for _ in range(n)]


def program(fn):
    if fn in ONE:
        call = f".[0] | {fn}"
    elif fn in TWO:
        call = f"{fn}(.[0]; .[1])"
    else:
        call = f"{fn}(.[0]; .[1]; .[2])"
    return DECODE + f' map(n) | try ({call}) catch ("ERR: " + tostring)'


def run(cmd, fn, text, env):
    p = subprocess.run(cmd + ["-c", program(fn)], input=text, capture_output=True,
                       text=True, timeout=600, env=env)
    return p.stdout.splitlines(), p.stderr.strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("jq")
    ap.add_argument("shim")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--cases", type=int, default=3000)
    ap.add_argument("--fn", action="append")
    ap.add_argument("--show", type=int, default=3)
    ap.add_argument("--no-fma", action="store_true")
    a = ap.parse_args()
    env = dict(os.environ, PATHFINDER_ENGINE="native")
    if a.no_fma:
        env["GLIBC_TUNABLES"] = NO_FMA
    jq_env = env
    total = 0
    for fn in a.fn or ONE + TWO + THREE:
        r = random.Random(f"{a.seed}:{fn}")
        cases = [args(r, fn) for _ in range(a.cases)]
        text = "".join(json.dumps(c) + "\n" for c in cases)
        (want, werr), (got, gerr) = run([a.jq], fn, text, jq_env), run([a.shim], fn, text, env)
        if len(want) != len(cases) or len(got) != len(cases):
            print(f"{fn}: a side stopped early ({len(want)}, {len(got)} of {len(cases)})"
                  f"\n  jq   {werr[:200]}\n  shim {gerr[:200]}")
            total += len(cases)
            continue
        bad = [(c, w, g) for c, w, g in zip(cases, want, got) if w != g]
        total += len(bad)
        print(f"{fn}: {len(bad)} of {len(cases)} differ")
        for c, w, g in bad[:a.show]:
            print("  ", json.dumps(c), "\n     jq  ", w, "\n     shim", g)
    print(f"{total} differ")
    sys.exit(1 if total else 0)


main()
