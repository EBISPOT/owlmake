#!/usr/bin/env python3
"""survey.py: for each clone, the ODK folder, the release its Makefile is stamped with, the edit file's and the
imports' size, and each make line of its workflows with the image it runs in. Writes survey.tsv and lines.tsv."""
import glob, os, re, yaml
W = "/home/user/small-odk/"
sv = open(W + "survey.tsv", "w"); ln = open(W + "lines.raw.tsv", "w"); rows = []
for l in open(W + "repos.tsv"):
    repo, odk, ids = l.rstrip("\n").split("\t"); d = W + "clones/" + repo.split("/")[1]
    if not os.path.exists(d + "/.git/index"): continue
    mk = [m for m in glob.glob(d + "/**/Makefile", recursive=True) if "ODK" in open(m, errors="replace").read(3000)]
    for m in mk:
        o = os.path.dirname(m); rel = os.path.relpath(o, d); head = open(m, errors="replace").read()
        v = re.search(r"ODK (?:Version|_VERSION_MAKEFILE)[ =:]*v?([\w.-]+)", head); v = v.group(1) if v else "?"
        y = [os.path.basename(f) for f in glob.glob(o + "/*-odk.y*ml")]
        edit = sum(os.path.getsize(f) for f in glob.glob(o + "/*-edit.*") + glob.glob(o + "/*-src.*") if not f.endswith(".tsv"))
        imp = sum(os.path.getsize(f) for f in glob.glob(o + "/imports/*") if os.path.isfile(f)); comp = sum(os.path.getsize(f) for f in glob.glob(o + "/components/*") if os.path.isfile(f))
        rows.append((edit + imp, repo, rel, v, ",".join(y), edit, imp, comp))
    for w in sorted(glob.glob(d + "/.github/workflows/*.y*ml")):
        try: doc = yaml.safe_load(open(w))
        except Exception as e: ln.write(f"{repo}\t{os.path.basename(w)}\tUNREADABLE\n"); continue
        for j, job in (doc.get("jobs") or {}).items():
            c = job.get("container"); c = c.get("image") if isinstance(c, dict) else c
            for s in job.get("steps") or []:
                for r in (s.get("run") or "").split("\n"):
                    if re.search(r"(^|[\s;&|])make\s", r) or "run.sh" in r or "robot " in r: ln.write(f"{repo}\t{os.path.basename(w)}\t{c}\t{r.strip()}\n")
for r in sorted(rows): sv.write("\t".join(map(str, r[1:])) + "\n")
