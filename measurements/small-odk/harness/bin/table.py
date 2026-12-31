#!/usr/bin/env python3
"""table.py [OUT]: one row for each repository and line, from results/; with OUT, the tables go there as well:
OUT/runs.tsv (each run) and OUT/REPO/CASE.tsv (each file either side wrote)."""
import os, re, shutil, sys
W = "/home/user/small-odk/"; R = W + os.environ.get("RESULTS", "results") + "/"
COMMIT = dict(l.split("\t")[:2] for l in open(W + "commits.tsv"))  # binary -> commit
def meta(p):
    if not os.path.exists(p): return None
    h, l = open(p).read().rstrip("\n").split(" line=", 1); d = dict(re.findall(r"(\w+)=(\S+)", h)); d["line"] = l; return d
JUDGED = {tuple(l.split("\t")[:4]) for l in open(W + "judged.tsv")}  # REPO CASE FILE, owlmake's SHA-256: differs by chance, as ROBOT run again over one file showed
FAULTS = {tuple(l.split("\t")[:4]) for l in open(W + "faults.tsv")}  # the same of a file that differs because the tool is wrong
def kind(s, f):
    if "/tmp/plugins/" in f: return "plugin"
    if s == "same": return "same"
    if s == "only_om_same_bytes" and f.startswith("imports/"): return "again"  # rsync leaves a copy of the same size and time as it is, owlmake copies it
    if s.endswith("_time"): return "time"
    if s.startswith(("differs_as_reference_2", "differs_as_a_repeat")) or s.startswith(("differs_reference_too_lines_same", "differs_reference_too_values_same", "differs_reference_too_rows_same")) or s.endswith("_label"): return "chance"
    return "look"
EXTRA = {"obo-relations", "cell-ontology", "bio-attribute-ontology"}  # built before; run again as a check, and no row of the forty
extra = []
runs = []; rows = []; tot = {}
for l in open(W + "survey.tsv"):
    repo, rel, v = l.split("\t")[:3]; r = repo.split("/")[1]
    if not os.path.isdir(R + r): continue
    for c in [x.split("\t")[1] for x in open(W + "lines.tsv") if x.startswith(r + "\t")]:
        m = {s: meta(f"{R}{r}/{c}.{s}.meta") for s in ("odk", "odk2", "om")}
        for s in m:
            if m[s]: runs.append([r, c, s, m[s]["exit"], m[s]["seconds"], m[s]["peak_gb"], open(f"{R}{r}/{c}.om.binary").read().strip() if s == "om" else "", m[s]["start"], m[s]["line"]])
        if not (m["odk"] and m["om"] and os.path.exists(f"{R}{r}/{c}.tsv")): continue
        n = {}; look = []
        for x in open(f"{R}{r}/{c}.tsv").readlines()[1:]:
            s, f = x.split("\t")[:2]; k = "chance" if (r, c, f, x.split("\t")[5].strip()) in JUDGED else "tool" if (r, c, f, x.split("\t")[5].strip()) in FAULTS else kind(s, f); n[k] = n.get(k, 0) + 1
            if k == "look": look.append(f"{s} {f}")
        t = [x.rstrip("\n").split("\t") for x in open(f"{R}{r}/{c}.tsv").readlines()[1:]]
        a = sum(1 for x in t if x[4] and "/tmp/plugins/" not in x[1]); b = sum(1 for x in t if x[5])
        ex = lambda d: d["exit"] + (" (out of memory)" if d["oom"] == "true" else "")
        g = lambda k: n.get(k, 0)
        (extra if r in EXTRA else rows).append(f"| {repo} {v} | `{m['odk']['line']}` | {a} / {b} | {g('same')} | {g('chance')} | {g('time')} | {g('tool')} | {g('look')} | {ex(m['odk'])} / {ex(m['om'])} | {m['odk']['seconds']} s, {m['odk']['peak_gb']} GB | {m['om']['seconds']} s, {m['om']['peak_gb']} GB | `{COMMIT[open(f'{R}{r}/{c}.om.binary').read().strip()]}` |")
        for k in n if r not in EXTRA else (): tot[k] = tot.get(k, 0) + n[k]
        for x in look: print("LOOK", r, c, x, file=sys.stderr)
        if len(sys.argv) > 1: os.makedirs(f"{sys.argv[1]}/{r}", exist_ok=True); shutil.copy(f"{R}{r}/{c}.tsv", f"{sys.argv[1]}/{r}/{c}.tsv")
print("| Repository | Line | Files, ODK / owlmake | Same bytes | By chance | A time | ROBOT's fault | owlmake's | Exit, ODK / owlmake | ODK | owlmake | owlmake at |\n|" + "---|" * 12); print("\n".join(rows)); print(tot, len({r[0] for r in runs} - EXTRA), "repositories")
if extra: open(W + "extra.md", "w").write("\n".join(extra) + "\n")
if len(sys.argv) > 1:
    with open(sys.argv[1] + "/runs.tsv", "w") as o: o.write("repository\tcase\tside\texit\tseconds\tpeak_gb\tbinary\tstart\tline\n"); o.writelines("\t".join(map(str, r)) + "\n" for r in runs)
