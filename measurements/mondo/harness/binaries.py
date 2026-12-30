#!/usr/bin/env python3
"""binaries.py OLD: files of owlmake's whose bytes are not those an earlier binary wrote (OLD holds CASE/out of those runs)."""
import os, sys
old = sys.argv[1]; n = 0; names = {}
def f(p): return {l.split("\t")[0]: l.rstrip("\n").split("\t")[1:3] for l in open(p)} if os.path.exists(p) else {}
for c in sorted(os.listdir(old)):
    if not os.path.exists(f"runs/{c}/om/done"): print(c, "is not done"); continue
    i = 1
    while os.path.exists(f"{old}/{c}/out/{i}.line"):
        a, b = f(f"{old}/{c}/out/{i}.files"), f(f"runs/{c}/om/out/{i}.files"); n += len(b)
        for k in set(a) | set(b):
            if a.get(k) != b.get(k): names.setdefault(os.path.basename(k), []).append(f"{c} {i}")
        i += 1
print(n, "files;", {k: len(v) for k, v in names.items()})
