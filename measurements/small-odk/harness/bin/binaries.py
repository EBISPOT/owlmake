#!/usr/bin/env python3
"""binaries.py OLD: the files om wrote in each case with the binary of old/OLD beside those it wrote now, by hash."""
import glob, os, sys
W = "/home/user/small-odk/"; O = W + "old/" + sys.argv[1] + "/"
def rd(p): return {l.split("\t")[0]: l.rstrip("\n").split("\t")[1:] for l in open(p)}
def wrote(d, r, c):
    b, a = rd(f"{W}results/{r}/pristine.om"), rd(f"{d}{r}/{c}.om.after"); return {f: a[f][2] for f in a if (f not in b or a[f][1:] != b[f][1:]) and not f.endswith("owlmake.yaml")}
n = same = 0; none = []
for p in sorted(glob.glob(O + "*/*.om.after")):
    r, c = p.split("/")[-2], os.path.basename(p)[:-9]
    if not os.path.exists(f"{W}results/{r}/{c}.om.after"): none.append(f"{r}/{c}"); continue
    a, b = wrote(O, r, c), wrote(W + "results/", r, c); n += len(set(a) | set(b)); d = [f for f in sorted(set(a) | set(b)) if a.get(f) != b.get(f)]; same += len(set(a) | set(b)) - len(d)
    ex = [open(f"{x}{r}/{c}.om.meta").read().split()[0] for x in (O, W + "results/")]
    if ex[0] != ex[1]: print(r, c, "status", ex)
    for f in d: print(r, c, f, "new only" if f not in a else "old only" if f not in b else "differs")
print(n, "files,", same, "the same;", "not run yet:", none)
