#!/usr/bin/env python3
"""written.py REPO OUT: the runs of REPO (hpo | upheno) as OUT/runs.tsv, and as OUT/<case>.tsv every file either side
wrote in a run, with its size and SHA-256 on each side. A size is empty where the file was cleared away before sizes were taken."""
import hashlib, importlib, os, re, sys
M = "/home/user/measure/"
repo, out = sys.argv[1:3]; sys.argv = [sys.argv[0], "none"]
sys.stdout, keep = open(os.devnull, "w"), sys.stdout
table = importlib.import_module("uptable" if repo == "upheno" else "table")
sys.stdout = keep
def sha(p): return hashlib.sha256(open(p, "rb").read()).hexdigest()[:12]
def binary(run):
    if repo == "upheno": return sha(M + open(M + "upheno-binary").read().strip())
    # the import lines, the import case and the release were run again with the head's binary
    return sha(M + ("last/om" if run in ("hpo.imports", "hpo.definitions", "case.importterms", "hpo.full") else "final/om"))
SIZES = {}
def size(run, f):
    if run not in SIZES: SIZES[run] = dict(l.rstrip("\n").split("\t")[::-1] for l in open(f"{M}out/{run}/sizes")) if os.path.isfile(f"{M}out/{run}/sizes") else {}
    return SIZES[run].get(f, "")
def chance(tag, f):
    if repo == "upheno": return table.chance(tag, f)
    return os.path.basename(f) in table.CHANCE
def name(tag): return re.sub(r"^(up|hpo)\.", "", tag).replace(".", "_")
os.makedirs(out, exist_ok=True)
of = (lambda d: d.startswith("up.")) if repo == "upheno" else (lambda d: re.match(r"(hpo|case|own)\.", d))
FAILED = {"hpo.qc"}  # stopped for a plugin Maven could not fetch, and run again as hpo.qc2
tags = sorted({re.sub(r"\.(odk|om)$", "", d) for d in os.listdir(M + "out") if of(d) and re.search(r"\.(odk|om)$", d)} - FAILED)
runs = open(f"{out}/runs.tsv", "w"); runs.write("case\tside\texit\tseconds\tpeak_gb\tbinary\tline\n")
def write(case, rows):
    if rows: open(f"{out}/{case}.tsv", "w").write("state\tpath\t%s_size\t%s_size\t%s_sha256\t%s_sha256\n" % (HEAD * 2) + "".join("\t".join(r) + "\n" for r in rows))
for t in tags:
    sides = [s for s in ("odk", "om") if os.path.isfile(f"{M}out/{t}.{s}/manifest")]
    if not sides: continue
    for s in sides:
        e, secs, mb, line = table.st(f"{t}.{s}")
        runs.write("\t".join([name(t), s, e, secs, f"{int(mb)/1024:.1f}", binary(t) if s == "om" else "", line]) + "\n")
    HEAD, twice = ("odk", "om"), None
    if sides == ["odk"]:  # a second run of ODK's side, beside its first
        twice = re.sub(r"2$", "", t)
        if twice == t or not os.path.isfile(f"{M}out/{twice}.odk/manifest"): continue
        HEAD = ("first", "second")
    a, b = (table.man(f"{twice}.odk"), table.man(f"{t}.odk")) if twice else (table.man(t + ".odk"), table.man(t + ".om"))
    A, B = (f"{twice}.odk", f"{t}.odk") if twice else (f"{t}.odk", f"{t}.om")
    rows = []
    for f in sorted(set(a) | set(b)):
        x, y = a.get(f, ""), b.get(f, "")
        s = "only_" + HEAD[1] if not x else "only_" + HEAD[0] if not y else "same" if x == y else "differs" if twice or not chance(t, f) else "by_chance"
        m, n = size(A, f) if x else "", size(B, f) if y else ""
        if x == y: m = n = m or n
        rows.append([s, f, m, n, x, y])
    write(name(t) if not twice else name(twice) + "_two_odk_runs", rows)
