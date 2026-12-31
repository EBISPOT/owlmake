#!/usr/bin/env python3
"""drycmp.py DIR: what `make -n` and `om make -n` print for each line, a command that make prints over several
lines (a backslash at the end) joined, each run of blanks one blank, comments left out; compared in order. The command
that prints the day stands as the day, and the files make removes at its end in one order."""
import re, sys, difflib, os, time
DAY = time.strftime("%Y-%m-%d")
d = sys.argv[1]; show = int(sys.argv[2]) if len(sys.argv) > 2 else 3
def cmds(p):
    t = open(p, errors="replace").read()
    t = re.sub(r"\\\n\s*", " ", t)
    out = []
    for l in t.split("\n"):
        l = re.sub(r"\s+", " ", l).strip()
        if not l or l.startswith("#") or l.startswith("make: ") or l.startswith("make["): continue
        l = re.sub(r"\s#\s.*$", "", l).strip().replace("`date +%Y-%m-%d`", DAY)
        if l.startswith("rm subsets/"): l = "rm " + " ".join(sorted(l.split()[1:]))
        out.append(l)
    return out
n = 1
while os.path.exists(f"{d}/{n}.odk.out"):
    a, b = cmds(f"{d}/{n}.odk.out"), cmds(f"{d}/{n}.om.out")
    same = a == b
    print(n, "same" if same else "DIFFERENT", len(a), len(b), "exit", open(f"{d}/{n}.odk.exit").read().strip(), open(f"{d}/{n}.om.exit").read().strip())
    if not same:
        k = 0
        for l in difflib.unified_diff(a, b, "make", "om", n=0, lineterm=""):
            if l[:2] in ("--", "++", "@@"): continue
            print("   ", l[:300]); k += 1
            if k >= show: break
    n += 1
