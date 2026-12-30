#!/usr/bin/env python3
"""compare.py CASE [A] [B]: for each line of the case, what each side wrote and whether the bytes agree.
A and B default to odk and om. Files that differ are named in runs/CASE/A-B.N.diff."""
import os, sys
c = sys.argv[1]; A = sys.argv[2] if len(sys.argv) > 2 else "odk"; B = sys.argv[3] if len(sys.argv) > 3 else "om"
R = f"/home/user/mondo/runs/{c}"
def rd(p, d="-"):
    try: return open(p).read().strip()
    except OSError: return d
def files(s, n):
    out = {}
    for l in rd(f"{R}/{s}/out/{n}.files", "").split("\n"):
        if l: p, z, h = l.split("\t") if l.count("\t") == 2 else (l.split("\t") + [""])[:3]; out[p] = (z, h)
    return out
n = 1
IGN = ("robot-plugins/", "plugins/", ".owlmake", "owlmake.yaml")
while os.path.exists(f"{R}/{A}/out/{n}.line") or os.path.exists(f"{R}/{B}/out/{n}.line"):
    a, b = files(A, n), files(B, n)
    same = sorted(p for p in a if p in b and a[p] == b[p]); diff = sorted(p for p in a if p in b and a[p] != b[p])
    oa = sorted(p for p in a if p not in b); ob = sorted(p for p in b if p not in a)
    gb = lambda s: f"{int(rd(f'{R}/{s}/out/{n}.mem', '0'))/1e9:.1f} GB"
    print(f"{n}. {rd(f'{R}/{A}/out/{n}.line')}\n   exit {rd(f'{R}/{A}/out/{n}.exit')}/{rd(f'{R}/{B}/out/{n}.exit')}  written {len(a)}/{len(b)}  same {len(same)}  different {len(diff)}  only {A} {len(oa)}  only {B} {len(ob)}  time {rd(f'{R}/{A}/out/{n}.secs')}/{rd(f'{R}/{B}/out/{n}.secs')} s  mem {gb(A)}/{gb(B)}")
    with open(f"{R}/{A}-{B}.{n}.diff", "w") as f:
        for k, l in (("different", diff), (f"only-{A}", oa), (f"only-{B}", ob)):
            for p in l: f.write(f"{k}\t{p}\t{a.get(p, ('',))[0]}\t{b.get(p, ('',))[0]}\n")
    for l in open(f"{R}/{A}-{B}.{n}.diff").read().split("\n")[:25]:
        if l: print("     " + l)
    n += 1
