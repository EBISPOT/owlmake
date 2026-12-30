#!/usr/bin/env python3
"""uptable.py TAG...: one Markdown row for each uPheno line both sides have run, from the manifests."""
import os, sys, re
M = "/home/user/measure/out"
# shown by two runs of ODK's `test` (TWICE), or by ROBOT over the class's own axioms (LABEL): a heading names one of two labels
TWICE = {"upheno-cross-species.sssom.ttl", "upheno-species-independent.sssom.ttl"}
LABEL = {"merged.owl", "merged_import.owl", "upheno-preprocess.owl", "upheno-preprocess-dosdp-labels.owl", "merged-upheno-edit.ofn"}
# the order of a query's rows: two runs of ROBOT over one file, or of the target, give two
ORDER = {"ontologyterms.txt", "all_pattern_terms.txt", "pre_seed.txt"}
# a random identifier, and the order of random identifiers: two runs of the case give two
IDENTIFIER = {"upheno-species-independent-merged.sssom.tsv", "upheno-species-independent-inverted.sssom.tsv", "upheno-species-independent-sorted.sssom.tsv"}
BLOCKS = {"upheno-species-independent-eq.sssom.owl"}
def man(d): return {l.rstrip("\n").split("\t", 1)[1]: l.split("\t", 1)[0] for l in open(f"{M}/{d}/manifest")}
def st(d): return re.search(r"status=(\d+) oom=\S+ secs=(\d+) peakMB=(\d+)\s+line=(.*)", open(f"{M}/{d}/status").read()).groups()
def chance(t, f):
    n = os.path.basename(f)
    # settled over ODK's files before they were cleared away: owlmake's file is still the one settled then
    if not os.path.exists(f"{M}/{t}.odk/files/{f}"):
        return n in TWICE | ORDER | LABEL | IDENTIFIER | BLOCKS and man(t + ".om")[f] == {l.rstrip("\n").split("\t", 1)[1]: l.split("\t", 1)[0] for l in open(f"/home/user/measure/keep/up10/{t}.om/manifest")}[f]
    n = os.path.basename(f); a, b = (open(f"{M}/{t}.{s}/files/{f}", errors="replace").read() for s in ("odk", "om"))
    if n in TWICE:
        one = r"\[ a owl:Axiom ;.*?(?= \](?:,\n| ;\n| \.\n))"
        def settled(x): o = iter(sorted(re.findall(one, x, re.S))); return re.sub(one, lambda _: next(o), x, flags=re.S)
        return settled(a) == settled(b)
    if n in IDENTIFIER: return [l for l in a.split("\n") if not l.startswith("# mapping_set_id:")] == [l for l in b.split("\n") if not l.startswith("# mapping_set_id:")]
    if n in BLOCKS: return sorted(a.split("\n\n")) == sorted(b.split("\n\n"))
    if n in ORDER: return sorted(a.split("\n")) == sorted(b.split("\n"))
    if n in LABEL:
        d = [(x, y) for x, y in zip(a.split("\n"), b.split("\n")) if x != y]
        return a.count("\n") == b.count("\n") and all(re.match(r"# (Class|Annotation Property): <[^>]*(MGPO_0002217|hasDbXref)>", x) and re.sub(r"\(.*", "", x) == re.sub(r"\(.*", "", y) for x, y in d)
    return False
tot = [0] * 5
for t in sys.argv[1:]:
    if not all(os.path.exists(f"{M}/{t}.{s}/manifest") for s in ("odk", "om")): print(f"| {t} | – pending |"); continue
    a, b = man(t + ".odk"), man(t + ".om"); jar = {f for f in a if "/plugins/" in f and f.endswith(".jar")}
    dif = [f for f in a if f in b and a[f] != b[f]]; ch = [f for f in dif if chance(t, f)]
    oa, ob = set(a) - set(b) - jar, set(b) - set(a); A, B = st(t + ".odk"), st(t + ".om")
    print(f"| `{A[3]}` | {len(a)-len(jar)} / {len(b)} | {sum(b.get(f)==a[f] for f in a)} | {len(dif)-len(ch)} | {len(ch)} | {len(oa)} | {len(ob)} | {A[0]} / {B[0]} | {A[1]} s, {int(A[2])/1024:.1f} GB | {B[1]} s, {int(B[2])/1024:.1f} GB |")
    for k, l in (("different", [f for f in dif if f not in ch]), ("only ODK", sorted(oa)[:12]), ("only owlmake", sorted(ob)[:12])):
        if l: print(f"    {t} {k}: {', '.join(l[:12])}")
