#!/usr/bin/env python3
"""twice.py: the files that two runs of owlmake over one line wrote with other bytes: the run in results/ and the last one put aside."""
import glob, os, collections
W = "/home/user/small-odk/"; tot = collections.Counter()
def read(p): return {l.split("\t")[0]: l.rstrip("\n").split("\t")[-1] for l in open(p)}
for a in sorted(glob.glob(W + "results/*/*.om.after")):
    r, c = a.split("/")[-2], os.path.basename(a)[:-9]
    olds = [p for p in glob.glob(W + f"old/*/{r}/{c}.om.after") if "oom" not in p and "disk" not in p and "cut" not in p]
    if not olds: continue
    o = max(olds, key=os.path.getmtime); x, y = read(a), read(o)
    for f in x.keys() | y.keys():
        if f not in x or f not in y: tot["one side"] += 1; print("ONE SIDE", r, c, f); continue
        same = x[f] == y[f]
        tot[same] += 1
        if not same: print(r, c, f, o.split("/")[-3])
print(dict(tot))
