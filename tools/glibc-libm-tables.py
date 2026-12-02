#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
"""Write glibc 2.39's libm tables as Rust (crates/pathfinder-libm/src/tables.rs).

    tools/glibc-libm-tables.py path/to/glibc-2.39/sysdeps/ieee754/dbl-64 \\
        > crates/pathfinder-libm/src/tables.rs
    rustfmt --edition 2024 crates/pathfinder-libm/src/tables.rs

jq 1.8.1's release binary links glibc 2.39 statically; these are the tables
its math functions read. The tarball is nixpkgs' `glibc.src` at
`nixos-24.05` (`glibc-2.39.tar.xz`, sha256
`f77bd47cf8170c57365ae7bf86696c118adb3b120d3259c64c502d3dc1e2d926`).
Every value is written as its bits, so nothing is rounded on the way.
Read:

- `e_exp_data.c`, `e_log_data.c`, `e_log2_data.c`, `e_pow_log_data.c`:
  Arm's tables and coefficients for `exp`, `exp2`, `exp10`, `log`, `log2`
  and `pow`;
- `sincostab.c`, `utan.tbl`, `uatan.tbl`, `asincos.tbl`: IBM's tables for
  `sin`, `cos`, `tan`, `atan`, `atan2`, `asin` and `acos`,
  written as 32-bit words; the `BIG_ENDI` half is read, high word first;
- `root.tbl`, `powtwo.tbl`: the decimal tables `asin` and `acos` start a
  square root from;
- `e_j0.c`, `e_j1.c`, `e_jn.c`, `e_lgamma_r.c`, `lgamma_neg.c`: every
  `static const double` of fdlibm's Bessel functions and `lgamma`, and of
  glibc's `lgamma` below -2, read as C reads its literals.

The script reads the tables only; nothing of glibc's C runs.
"""

import re
import struct
import sys

HEXFLOAT = r"[-+]?0x[0-9a-fA-F]*\.?[0-9a-fA-F]*p[-+]?\d+"
HEXINT = r"0x[0-9a-fA-F]+"
# A literal, a hex integer's bits, or a literal scaled by a power of two
# (`0x1.555555555556p-2 * -2`, as `e_pow_log_data.c` writes them).
NUMBER = re.compile(rf"({HEXFLOAT})(?:\s*\*\s*([-+]?\d+))?|({HEXINT})")


def bits(x):
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def strip(c):
    """The C text without comments or preprocessor lines."""
    c = re.sub(r"/\*.*?\*/", "", c, flags=re.S)
    c = re.sub(r"//[^\n]*", "", c)
    return "\n".join(l for l in c.splitlines() if not l.lstrip().startswith("#"))


def field(c, name):
    """The text of `.name = …` up to the comma that ends it."""
    m = re.search(rf"\.{name}\s*=", c)
    if not m:
        sys.exit(f"no .{name}")
    i, depth = m.end(), 0
    for j in range(i, len(c)):
        if c[j] == "{":
            depth += 1
        elif c[j] == "}":
            depth -= 1
        elif c[j] == "," and depth == 0:
            return c[i:j]
    return c[i:]


def scalar(c, name, n):
    """A field written as one literal, times or over `N`."""
    text = field(c, name).strip()
    m = re.fullmatch(rf"({HEXFLOAT})\s*(?:([*/])\s*N)?", text)
    if not m:
        sys.exit(f".{name}: {text!r}")
    v = float.fromhex(m.group(1))
    if m.group(2) == "*":
        v *= n
    elif m.group(2) == "/":
        v /= n
    return bits(v)


def numbers(text, pad_macro=None):
    """The bits of every literal in `text`; hex integers are bits already.
    `pad_macro` names a macro `A(a,b,c)` that stands for `{a,0,b,c}`."""
    if pad_macro:
        text = re.sub(rf"{pad_macro}\(([^)]*)\)",
                      lambda m: "{" + m.group(1).split(",")[0] + ",0x0p0,"
                      + ",".join(m.group(1).split(",")[1:]) + "}", text)
    out = []
    for f, scale, i in NUMBER.findall(text):
        if f:
            v = float.fromhex(f) * (int(scale) if scale else 1)
            out.append(bits(v))
        else:
            out.append(int(i, 16))
    return out


def big_endian_words(c, start):
    """The doubles of an IBM table from the `BIG_ENDI` half of its source:
    pairs of 32-bit words, high first, from `start` (a regex for the
    table's opening) to the end of that half."""
    i = c.index(start)
    j = c.index("#else", i)
    words = [int(w, 16) for w in re.findall(r"0[xX]([0-9a-fA-F]+)", c[i:j])]
    return [(words[k] << 32) | words[k + 1] for k in range(0, len(words), 2)]


DECIMAL = r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?"
LITERAL = re.compile(rf"[-+]?0[xX][0-9a-fA-F]*\.?[0-9a-fA-F]*[pP][-+]?\d+|{DECIMAL}")


def literal(text):
    """The double a C literal spells, as C rounds it."""
    t = text.strip()
    return float.fromhex(t) if "x" in t.lower() else float(t)


def declarations(c):
    """Every `static const double` of `c`: (name, [values], is_array)."""
    out = []
    for body in re.findall(r"static const double\s+(.*?);", c, re.S):
        depth, start, parts = 0, 0, []
        for j, ch in enumerate(body):
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
            elif ch == "," and depth == 0:
                parts.append(body[start:j])
                start = j + 1
        parts.append(body[start:])
        for part in parts:
            m = re.match(r"\s*(\w+)\s*((?:\[\d*\])*)\s*=\s*(.*)", part, re.S)
            if not m:
                continue
            name, dims, value = m.groups()
            if dims:
                vals = [literal(v) for v in LITERAL.findall(value)]
                out.append((name, vals, True))
            else:
                out.append((name, [literal(value)], False))
    return out


def emit(name, kind, vals, doc):
    print(f"/// {doc}")
    if kind == "u64":
        body = ", ".join(f"0x{v:016x}" for v in vals)
        print(f"pub static {name}: [u64; {len(vals)}] = [{body}];\n")
    else:
        body = ", ".join(f"f64::from_bits(0x{v:016x})" for v in vals)
        print(f"pub static {name}: [f64; {len(vals)}] = [{body}];\n")


def emit_const(name, v, doc):
    print(f"/// {doc}")
    print(f"pub const {name}: f64 = f64::from_bits(0x{v:016x});\n")


def main():
    src = sys.argv[1]
    read = lambda name: strip(open(f"{src}/{name}", encoding="utf-8").read())
    # REUSE-IgnoreStart
    print("// SPDX-FileCopyrightText: 1993 Sun Microsystems, Inc.")
    print("// SPDX-FileCopyrightText: 2001-2024 Free Software Foundation, Inc.")
    print("// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>")
    print("// SPDX-License-Identifier: SunPro AND LGPL-2.1-or-later\n")
    # REUSE-IgnoreEnd
    print("//! glibc 2.39's libm tables, written by `tools/glibc-libm-tables.py`")
    print("//! from glibc's `sysdeps/ieee754/dbl-64`. Do not edit.")
    print("//!")
    print("//! The constants of fdlibm's functions: Developed at SunPro, a Sun")
    print("//! Microsystems, Inc. business. Permission to use, copy, modify, and")
    print("//! distribute this software is freely granted, provided that this")
    print("//! notice is preserved.\n")
    print("#![allow(dead_code, clippy::unreadable_literal, reason = \"generated: every constant of the sources \\")
    print("    is written, the ones the code names as `one` and `huge` too\")]\n")

    raw = lambda name: open(f"{src}/{name}", encoding="utf-8").read()

    c = raw("sincostab.c")
    emit("SINCOSTAB", "f64", big_endian_words(c, "__sincostab = { .i = {"),
         "`__sincostab` (`sincostab.c`): `sin`, its tail, `cos`, its tail, for each 1/128.")

    c = raw("utan.tbl")
    emit("UTAN_XFG", "f64", big_endian_words(c, "xfg[186][4] = {"),
         "`xfg` (`utan.tbl`): x_i, F_i, G_i, FF_i for `tan`, i = 16..201, in fours.")

    c = raw("uatan.tbl")
    emit("UATAN_CIJ", "f64", big_endian_words(c, "cij[241][7] = {"),
         "`cij` (`uatan.tbl`): x_0 and the coefficients for `atan` and `atan2` on (1/16, 1), in sevens.")

    c = raw("asincos.tbl")
    emit("ASNCS", "f64", big_endian_words(c, "asncs = { .i = {"),
         "`asncs` (`asincos.tbl`): the intervals and coefficients of `asin` and `acos`.")
    for file, name, rust in [("root.tbl", "inroot", "INROOT"), ("powtwo.tbl", "powtwo", "POWTWO")]:
        c = read(file)
        m = re.search(rf"{name}\[\d*\]\s*=\s*\{{(.*?)\}}", c, re.S)
        vals = [bits(float(v)) for v in re.findall(r"[-+]?\d+\.\d*(?:[eE][-+]?\d+)?", m.group(1))]
        emit(rust, "f64", vals, f"`{name}` (`{file}`), read as C reads its decimal literals.")

    for file, prefix in [("e_j0.c", "J0"), ("e_j1.c", "J1"), ("e_jn.c", "JN"),
                         ("e_lgamma_r.c", "LGAMMA"), ("lgamma_neg.c", "LGAMMA_NEG")]:
        for name, vals, array in declarations(read(file)):
            rust = f"{prefix}_{name.upper()}"
            if array:
                emit(rust, "f64", [bits(v) for v in vals], f"`{name}` (`{file}`).")
            else:
                emit_const(rust, bits(vals[0]), f"`{name}` (`{file}`).")

    c = read("e_exp_data.c")
    n = 128
    for f in ["invln2N", "shift", "negln2hiN", "negln2loN", "exp2_shift", "invlog10_2N",
              "neglog10_2hiN", "neglog10_2loN"]:
        emit_const(f"EXP_{f.upper()}", scalar(c, f, n), f"`__exp_data.{f}` (`e_exp_data.c`).")
    for f in ["poly", "exp2_poly", "exp10_poly"]:
        emit(f"EXP_{f.upper()}", "f64", numbers(field(c, f)), f"`__exp_data.{f}`.")
    emit("EXP_TAB", "u64", numbers(field(c, "tab")), "`__exp_data.tab`: `T[k]` and `H[k]`'s bits less `k << 52 / N`, in pairs.")

    for file, prefix, fields in [
        ("e_log_data.c", "LOG", ["ln2hi", "ln2lo"]),
        ("e_log2_data.c", "LOG2", ["invln2hi", "invln2lo"]),
        ("e_pow_log_data.c", "POW_LOG", ["ln2hi", "ln2lo"]),
    ]:
        c = read(file)
        for f in fields:
            emit_const(f"{prefix}_{f.upper()}", scalar(c, f, 0), f"`{f}` (`{file}`).")
        polys = ["poly"] if prefix == "POW_LOG" else ["poly", "poly1"]
        for f in polys:
            emit(f"{prefix}_{f.upper()}", "f64", numbers(field(c, f)), f"`{f}` (`{file}`).")
        tabs = ["tab"] if prefix == "POW_LOG" else ["tab", "tab2"]
        for f in tabs:
            emit(f"{prefix}_{f.upper()}", "f64",
                 numbers(field(c, f), pad_macro="A" if prefix == "POW_LOG" else None),
                 f"`{f}` (`{file}`), its structs flattened.")


main()
