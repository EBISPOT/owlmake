#!/usr/bin/env python3
"""compare.py CASE [CASE_ODK CASE_OM]: what each side wrote in a case, file by file.
A file is written by a side when its time or its bytes are not those it had before the line ran.
Writes results/CASE.tsv and prints the counts and every file that is not the same."""
import os, sys
W = "/home/user/uberon-work/results/"
case = sys.argv[1]; a, b = (sys.argv[2], sys.argv[3]) if len(sys.argv) > 3 else (case + ".odk", case + ".om")
IGNORE = ("src/ontology/Makefile", "src/ontology/uberon.Makefile", "src/ontology/uberon-odk.yaml", "src/ontology/owlmake.yaml", "src/ontology/diffs/Makefile", "src/ontology/diffs/owlmake.yaml", "owlmake.yaml")
def rd(p):
    d = {}
    for l in open(W + p):
        rel, size, mt, h = l.rstrip("\n").split("\t"); d[rel] = (int(size), int(mt), h)
    return d
def side(n):
    x, y = rd(n + ".before"), rd(n + ".after")
    w = {f for f in y if f not in x or x[f][1:] != y[f][1:]}
    return y, w, set(x) - set(y)
ya, wa, da = side(a); yb, wb, db = side(b)
rows = []
for f in sorted(wa | wb | da | db):
    if f in IGNORE: continue
    if f in da or f in db:
        s = "deleted-both" if f in da and f in db else ("deleted-odk" if f in da else "deleted-om")
    elif f in wa and f in wb: s = "same" if ya[f][2] == yb[f][2] else "different"
    elif f in wa: s = "only-odk" if f not in yb else ("only-odk-same-bytes" if ya[f][2] == yb[f][2] else "only-odk-wrote")
    else: s = "only-om" if f not in ya else ("only-om-same-bytes" if ya[f][2] == yb[f][2] else "only-om-wrote")
    rows.append((s, f, ya.get(f, ("-",))[0], yb.get(f, ("-",))[0]))
open(W + case + ".tsv", "w").writelines("\t".join(map(str, r)) + "\n" for r in rows)
n = {}
for r in rows: n[r[0]] = n.get(r[0], 0) + 1
print(case, "written odk", len(wa - set(IGNORE)), "om", len(wb - set(IGNORE)), n)
for m in (a, b):
    if os.path.exists(W + m + ".meta"): print("  ", m, open(W + m + ".meta").read().strip()[:260])
for r in rows:
    if r[0] != "same": print("  ", *r)
