#!/usr/bin/env python3
"""compare.py CASE [TAG]: every file a line of the case wrote on either side, line by line, by what it came to:
  same      the same bytes as make's (or, where the two runs of make differ, as one of them)
  chance    make's two runs differ in it, and owlmake's is not the bytes of either
  time      a file of timings or dates alone (tools/times.txt)
  om        any other difference: owlmake's
  make-only, om-only   written on one side
Prints a count for each line, and every file that is not `same`. runs/CASE/odk, odk2 and om.TAG hold the runs."""
import os, sys
M = "/home/user/go"; case = sys.argv[1]; tag = sys.argv[2] if len(sys.argv) > 2 else "e"
R = f"{M}/runs/{case}"
times = [l.strip() for l in open(f"{M}/tools/times.txt")] if os.path.exists(f"{M}/tools/times.txt") else []
skip = ("src/design_patterns/Makefile", "src/ontology/Makefile", "src/ontology/run.sh", "src/ontology/subsets/Makefile", "src/ontology/.scala-build/", "src/util/.scala-build/", "owlmake.yaml", ".git/")
def files(side, n):
    p = f"{R}/{side}/out/{n}.files"
    if not os.path.exists(p): return None
    rows = {}
    for l in open(p):
        f, size, sha = (l.rstrip("\n").split("\t") + ["", ""])[:3]
        if not any(s in f for s in skip): rows[f] = (size, sha)
    return rows
def one(side, n, what):
    p = f"{R}/{side}/out/{n}.{what}"
    return open(p).read().strip() if os.path.exists(p) else "-"
n = 1
while os.path.exists(f"{R}/odk/out/{n}.line"):
    a, b, o = files("odk", n), files("odk2", n), files(f"om.{tag}", n) or {}
    print(f"line {n}: {one('odk', n, 'line')}")
    print("  exit", one("odk", n, "exit"), one("odk2", n, "exit"), one(f"om.{tag}", n, "exit"), " seconds", one("odk", n, "secs"), one("odk2", n, "secs"), one(f"om.{tag}", n, "secs"),
          " GB", *[f"{int(m) / 2**30:.1f}" if m.isdigit() else "-" for m in (one("odk", n, "mem"), one("odk2", n, "mem"), one(f"om.{tag}", n, "mem"))])
    out = {}
    for f in sorted(set(a) | set(o)):
        if f not in o: k = "make-only"
        elif f not in a: k = "om-only"
        elif a[f] == o[f] or (b and b.get(f) == o[f]): k = "same"
        elif f in times: k = "time"
        elif b is not None and b.get(f) != a[f]: k = "chance"
        else: k = "om"
        out.setdefault(k, []).append(f)
    print("  " + ", ".join(f"{k} {len(v)}" for k, v in out.items()))
    for k, v in out.items():
        if k != "same":
            for f in v: print(f"    {k}\t{f}\t{(a.get(f) or ('', ''))[0]}\t{(o.get(f) or ('', ''))[0]}")
    n += 1
