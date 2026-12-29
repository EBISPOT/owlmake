#!/usr/bin/env python3
"""table.py [OMSUFFIX]: a markdown row for every measured case, from results/*.meta and *.after."""
import os, re, sys
W = "/home/user/uberon-work/results/"; SUF = sys.argv[1] if len(sys.argv) > 1 else ""
IGN = {"src/ontology/Makefile", "src/ontology/uberon.Makefile", "src/ontology/uberon-odk.yaml", "src/ontology/owlmake.yaml", "src/ontology/diffs/Makefile", "src/ontology/diffs/owlmake.yaml", "owlmake.yaml"}
def rd(p): return {l.split("\t")[0]: l.rstrip("\n").split("\t")[2:] for l in open(W + p)}
def side(n):
    x, y = rd(n + ".before"), rd(n + ".after")
    return y, {f for f in y if f not in x or x[f] != y[f]} - IGN
def meta(n): return dict(re.findall(r"(\w+)=(\S+)", open(W + n + ".meta").read()))
CLOCK = re.compile(r"\.info$|uberon-xrefs-extraction\.txt$|TESTLOG\.log$")
CHANCE = re.compile(r"/tmp/(uberon-edit\.owl|simple_seed\.txt\.2\.tmp|pre_seed\.txt|all_pattern_terms\.txt)$|(human-view|mouse-view|merged)\.owl$|tax-equivs\.owl$|xp-check\.err$|merged_import\.owl$")
print("| Case | Written, ODK / owlmake | Same | By chance | The clock | Different | Only ODK | Only owlmake | Exit | ODK | owlmake |\n|" + "---|" * 11)
for c in sys.argv[2:]:
    o, m = c + ".odk", c + SUF + ".om"
    if not (os.path.exists(W + o + ".meta") and os.path.exists(W + m + ".meta")): print("|", c, "| not there |"); continue
    ya, wa = side(o); yb, wb = side(m); jars = {f for f in wa if f.endswith(".jar")} - wb; wa -= jars
    both = wa & wb; same = {f for f in both if ya[f][-1] == yb[f][-1]}; d = both - same
    cl = {f for f in d if CLOCK.search(f)}; ch = {f for f in d - cl if CHANCE.search(f)}; rest = d - cl - ch
    a, b = meta(o), meta(m)
    print(f"| {c} | {len(wa)} / {len(wb)} | {len(same)} | {len(ch)} | {len(cl)} | {len(rest)} | {len(wa-wb)} | {len(wb-wa)} | {a['exit']} / {b['exit']} | {a['seconds']} s, {a['peak_gb']} GB | {b['seconds']} s, {b['peak_gb']} GB |")
    for t, s in (("different", rest), ("only odk", wa - wb), ("only om", wb - wa)):
        for f in sorted(s)[:12]: print(f"    {t}: {f}", file=sys.stderr)
    if jars: print(f"    {len(jars)} jars", file=sys.stderr)
