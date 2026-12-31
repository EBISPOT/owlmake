#!/usr/bin/env python3
"""strip.py CASE.SIDE: keep of a finished case's tree only the files the line wrote."""
import os, shutil, subprocess, sys
W = "/home/user/uberon-work/"; n = sys.argv[1]
def rd(p): return {l.split("\t")[0]: l.split("\t")[1:] for l in open(W + "results/" + p)}
x, y = rd(n + ".before"), rd(n + ".after"); out = W + "kept/written/" + n + "/"
for f in y:
    if x.get(f) != y[f]:
        os.makedirs(os.path.dirname(out + f), exist_ok=True); shutil.copy2(W + "trees/" + n + "/" + f, out + f)
t = W + "trees/" + n
if os.path.ismount(t): subprocess.run(["umount", t], check=True)
for d in (t, t + ".up", t + ".wk"): shutil.rmtree(d, ignore_errors=True)
