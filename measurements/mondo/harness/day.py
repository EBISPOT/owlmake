#!/usr/bin/env python3
"""day.py: whether owlmake's copy of a file, with the day of the reference's run put for the day of its own, has the reference's
digest. The two sides of a line may have run on two days, and MONDO writes the day into its version IRIs. What was found is kept
in tools/day.tsv by the two digests, as the kept copies go when a case is pruned."""
import datetime, gzip, hashlib, os
M = "/home/user/mondo"; T = f"{M}/tools/day.tsv"
FORMS = ("%Y-%m-%d", "%d:%m:%Y", "%Y%m%d", "%d/%m/%Y")
found = dict(l.rstrip("\n").split("\t")[:2] for l in open(T)) if os.path.exists(T) else {}
def days(case, side, n):
    o = f"{M}/runs/{case}/{side}/out/{n}"; out = []
    for p in (f"{o}.stamp", f"{o}.exit"):
        if os.path.exists(p): out.append(datetime.date.fromtimestamp(os.stat(p).st_mtime))
    return sorted(set(out))
def same(case, n, path, odk, om):
    """odk and om are the (size, digest) of each side"""
    key = f"{odk[1]} {om[1]}"
    if key in found: return found[key] == "yes"
    a, b = days(case, "odk", n), days(case, "om", n)
    if odk[0] != om[0] or not a or not b or a == b: return False
    p = f"{M}/runs/{case}/om/keep/{n}/{path}"; op = open
    if not os.path.exists(p): p += ".gz"; op = gzip.open
    if not os.path.exists(p): return False
    ok = False
    for x in a:
        for y in b:
            if x == y: continue
            h = hashlib.sha256(); rest = b""
            with op(p, "rb") as f:
                while True:
                    c = f.read(32 << 20); d = rest + c
                    if c: k = d.rfind(b"\n") + 1; d, rest = d[:k], d[k:]
                    for g in FORMS: d = d.replace(y.strftime(g).encode(), x.strftime(g).encode())
                    h.update(d)
                    if not c: break
            ok = ok or h.hexdigest() == odk[1]
    found[key] = "yes" if ok else "no"
    open(T, "a").write(f"{key}\t{found[key]}\t{case} {n} {path}\n")
    return ok
