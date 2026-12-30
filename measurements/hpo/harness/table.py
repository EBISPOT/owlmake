#!/usr/bin/env python3
"""table.py [TAG ...]: one Markdown row for each line both sides have run, from the manifests."""
import os, sys, re
M = "/home/user/measure/out"
CHANCE = {"basic-report.tsv", "synonyms.tsv", "xrefs.tsv", "ontologyterms.txt", "ontologyterms-test.txt", "validate.ofn", "hp-international.obo", "pre_seed.txt", "pattern_owl_seed.txt", "hp_labels.csv", "difference_release_base.md", "difference_release_base.tsv", "difference_release_base.yaml"}
SETLIKE = CHANCE - {"validate.ofn", "hp-international.obo"} - {f for f in CHANCE if f.startswith("difference")}
def lines(p):
    return sorted(b" ".join(sorted(l.replace(b"|", b" ").replace(b"\"", b" ").split())) for l in open(p, "rb").read().split(b"\n"))
def man(d): return {l.rstrip("\n").split("\t", 1)[1]: l.split("\t", 1)[0] for l in open(f"{M}/{d}/manifest")}
def st(d):
    m = re.search(r"status=(\d+) oom=\S+ secs=(\d+) peakMB=(\d+)\s+line=(.*)", open(f"{M}/{d}/status").read()); return m.groups()
tags = sys.argv[1:] or sorted({d.rsplit(".", 1)[0] for d in os.listdir(M) if d.endswith(".odk")})
print("| Line | Written ODK / owlmake | Same | Different | By chance | Only ODK | Only owlmake | Exit | ODK | owlmake |\n|---|---|---|---|---|---|---|---|---|---|")
for t in tags:
    if not all(os.path.exists(f"{M}/{t}.{s}/manifest") for s in ("odk", "om")): print(f"| {t} | – pending |"); continue
    a, b = man(t + ".odk"), man(t + ".om"); jar = {f for f in a if "/plugins/" in f and f.endswith(".jar")}
    dif = [f for f in a if f in b and a[f] != b[f]]; ch = [f for f in dif if os.path.basename(f) in CHANCE]
    oa, ob = set(a) - set(b) - jar, set(b) - set(a); A, B = st(t + ".odk"), st(t + ".om")
    print(f"| `{A[3]}` | {len(a)-len(jar)} / {len(b)} | {sum(b.get(f)==a[f] for f in a)} | {len(dif)-len(ch)} | {len(ch)} | {len(oa)} | {len(ob)} | {A[0]} / {B[0]} | {A[1]} s, {int(A[2])/1024:.1f} GB | {B[1]} s, {int(B[2])/1024:.1f} GB |")
    for k, l in (("different", [f for f in dif if f not in ch]), ("only ODK", sorted(oa)[:12]), ("only owlmake", sorted(ob)[:12])):
        if l: print(f"    {t} {k}: {', '.join(l)}")
    for f in ch:
        n = os.path.basename(f); p = [f"{M}/{t}.{s}/files/{f}" for s in ("odk", "om")]
        if n in SETLIKE and lines(p[0]) != lines(p[1]): print(f"    {t} NOT ONLY AN ORDER: {f}")
        if n.startswith("difference"):
            import subprocess; print("   ", t, n, subprocess.run(["python3", "/home/user/measure/cmpdiff.py", {"tsv": "csv"}.get(n.rsplit(".")[-1], n.rsplit(".")[-1]), p[1], p[0]], capture_output=True, text=True).stdout.strip())
