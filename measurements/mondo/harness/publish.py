#!/usr/bin/env python3
"""publish.py DEST: writes DEST/results: runs.tsv, a row for each line of each case on each side, and CASE.tsv, a row for each
file a line of the case wrote on either side, with its size and digest on both. A case that is not done on both sides is left
out and named. `chance` is a file of tools/chance.txt whose bytes differ;
`day` is one with the reference's digest once the day of its run is put for that of owlmake's (day.py)."""
import os, sys
sys.path.insert(0, "/home/user/mondo/tools"); import day
M = "/home/user/mondo"; R = f"{M}/runs"; D = f"{sys.argv[1]}/results"
os.makedirs(D, exist_ok=True)
rd = lambda p: open(p).read().strip() if os.path.exists(p) else ""
chance = {l.split()[0] for l in open(f"{M}/tools/chance.txt") if l.strip() and not l.startswith("#")}
void = {tuple(l.split()[:2]) for l in open(f"{M}/tools/void.txt")}  # lines the machine spoiled, run again in another case
def files(p): return {r[0]: r[1:] for r in (l.split("\t") for l in rd(p).split("\n") if l)}
def known(path): return path in chance or any(path.endswith("/" + c) for c in chance)
runs = [("case", "line", "side", "exit", "seconds", "peak_gb", "binary", "command")]; out = []
for c in sorted(os.listdir(R)):
    sides = [s for s in ("odk", "om") if os.path.exists(f"{R}/{c}/{s}/done")]
    if len(sides) < 2: out.append(f"{c} ({'+'.join(sides) or 'none'})")
    if not sides: continue
    rows = [("line", "state", "path", "odk_size", "om_size", "odk_sha256", "om_sha256")]
    n = max(int(f.split(".")[0]) for s in sides for f in os.listdir(f"{R}/{c}/{s}/out") if f.endswith(".exit"))
    for i in range(1, n + 1):
        if (c, str(i)) in void: continue
        for s in sides:
            o = f"{R}/{c}/{s}/out"; mem = rd(f"{o}/{i}.mem")
            runs.append((c, i, s, rd(f"{o}/{i}.exit"), rd(f"{o}/{i}.secs"), f"{int(mem)/1e9:.1f}" if mem.isdigit() else "", rd(f"{o}/binary")[:12] if s == "om" else "", rd(f"{o}/{i}.line").replace("\t", " ").replace("\n", "\\n")))
        if len(sides) < 2: continue
        a, b = files(f"{R}/{c}/odk/out/{i}.files"), files(f"{R}/{c}/om/out/{i}.files")
        for p in sorted(a.keys() | b.keys()):
            x, y = a.get(p, ["", ""]), b.get(p, ["", ""])
            state = "only_odk" if p not in b else "only_om" if p not in a else "same" if x == y else "chance" if known(p) else "day" if day.same(c, i, p, x, y) else "differs"
            rows.append((i, state, p, x[0], y[0], x[1] if len(x) > 1 else "", y[1] if len(y) > 1 else ""))
    if len(sides) == 2: open(f"{D}/{c}.tsv", "w").write("".join("\t".join(map(str, r)) + "\n" for r in rows))
open(f"{D}/runs.tsv", "w").write("".join("\t".join(map(str, r)) + "\n" for r in runs))
print("not done on both sides:", ", ".join(out) or "none")
