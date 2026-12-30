#!/usr/bin/env python3
"""labels.py: for each comment whose label owlmake gives otherwise than make's first run did, the labels that make's own runs of that repository gave the term."""
import collections, os, re
W = "/home/user/small-odk/"; BAN = re.compile(r"^# (?:Annotation Property|Object Property|Data Property|Class|Individual|Datatype)[^:]*: (\S+) \((.*)\)$")
seen = collections.defaultdict(lambda: collections.defaultdict(collections.Counter)); want = {}
def bans(p):
    return dict(m.groups() for m in map(BAN.match, open(p, encoding="utf-8", errors="replace").read().split("\n")) if m)
for l in open(W + "survey.tsv"):  # RO, at its end, is no repository of the forty
    r = l.split("\t")[0].split("/")[1]; D = f"{W}results/{r}/"
    if not os.path.isdir(D) or r in ("obo-relations", "cell-ontology", "bio-attribute-ontology"): continue
    for t in sorted(os.listdir(D)):
        if not t.endswith(".tsv"): continue
        c = t[:-4]
        for x in open(D + t).readlines()[1:]:
            s, f = x.split("\t")[:2]
            if not f.endswith((".ofn", ".owl")): continue
            b = {k: bans(p) for k in ("odk", "odk2", "om") if os.path.isfile(p := f"{W}trees/{r}/{c}.{k}.up/{f}")}
            for k in ("odk", "odk2"):
                for i, n in b.get(k, {}).items(): seen[r][i][n] += 1
            if "odk" in b and "om" in b:
                for i, n in b["om"].items():
                    if b["odk"].get(i, n) != n: want.setdefault((r, i), set()).add(n)
ok = 0
for (r, i), ns in sorted(want.items()):
    by_make = seen[r][i]; good = ns <= set(by_make); ok += good
    if not good or r == "foodon": print("both by make" if good else "ONLY ONE BY MAKE", r, i, dict(by_make), "owlmake", ns)
print(len(want), "terms,", ok, "of them with each label in make's own runs")
