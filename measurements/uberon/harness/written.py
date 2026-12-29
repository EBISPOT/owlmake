#!/usr/bin/env python3
"""written.py OUT: for each row of the tables, the files either side wrote, with size and SHA-256.
A file is written by a side when its time or its bytes are not those it had before the line ran."""
import os, sys
sys.argv, out = [sys.argv[0], "none"], sys.argv[1]
from pr_tables import CASES, LINES, OWN, W, side, meta
rows = [r[1:] for r in LINES + CASES + OWN] + [(c + "-ref", c + "-merge") for c in ("u1", "u2", "c1", "c2")]
def sizes(n): return dict(l.split("\t")[:2] for l in open(W + n + ".after"))
runs = open(os.path.join(out, "runs.tsv"), "w")
runs.write("case\tside\texit\tseconds\tpeak_gb\tbinary\tline\n")
for c, m in rows:
    n = c.removesuffix("-ref")
    with open(os.path.join(out, n + ".tsv"), "w") as f:
        f.write("state\tpath\todk_size\tom_size\todk_sha256\tom_sha256\n")
        (ya, wa), (yb, wb) = side(c + ".odk"), side(m + ".om")
        za, zb = sizes(c + ".odk"), sizes(m + ".om")
        for p in sorted(wa | wb):
            a, b = ya.get(p) if p in wa else None, yb.get(p) if p in wb else None
            s = "only_om" if not a else "only_odk" if not b else "same" if a[-1] == b[-1] else "differs"
            if s == "same" and p.startswith("src/ontology/md/"): continue  # one page for each class
            f.write("\t".join([s, p, za[p] if a else "", zb[p] if b else "", a[-1] if a else "", b[-1] if b else ""]) + "\n")
    for k, name in ((c + ".odk", "odk"), (m + ".om", "om")):
        d, line = meta(k), open(W + k + ".meta").read().split(" line=", 1)[1].strip()
        binary = open(W + k + ".binary").read()[:12] if name == "om" else ""
        runs.write("\t".join([n, name, d["exit"], d["seconds"], d["peak_gb"], binary, " ".join(line.split())]) + "\n")
