#!/usr/bin/env python3
"""compare.py REPO [CASE...]: what make (twice) and om wrote in each case, file by file.
A file is written by a side when its time or its bytes are not those it had before the line ran.
Writes results/REPO/CASE.tsv; prints one line for each case and every file that is not the same."""
import collections, glob, gzip, os, re, sys
W = "/home/user/small-odk/results/"; repo = sys.argv[1]; D = W + repo + "/"
taken = open(D + "taken-out").read().split() if os.path.exists(D + "taken-out") else []
rel = open(f"/home/user/small-odk/prist/{repo}.dir").read().strip()
IGN = {f"{rel}/{f}" for f in taken + ["owlmake.yaml"]}
def rd(p):
    d = {}
    for l in open(p):
        f, size, mt, h = l.rstrip("\n").split("\t"); d[f] = (int(size), mt, h)
    return d
def side(n):
    x, y = rd(D + n + ".before"), rd(D + n + ".after")
    return y, {f for f in y if f not in x or x[f][1:] != y[f][1:]} - IGN, set(x) - set(y) - IGN
G = re.compile(r"_:genid\w*|genid\w*|_:b\w+|_:B\w+")
def lines(c, s, f):
    """the lines of one side's copy, sorted, with the numbers of unnamed nodes taken out; None where it is not kept"""
    p = f"/home/user/small-odk/trees/{repo}/{c}.{s}.up/{f}"
    if not os.path.isfile(p) or f.endswith(".db.gz") or os.path.getsize(p) > 200 << 20: return None  # databases.py compares a database by its rows
    b = open(p, "rb").read(); b = gzip.decompress(b) if f.endswith(".gz") else b
    t = b.decode("utf-8", "replace")
    if f.endswith(".json"): t = re.sub(r"\n+", "\n", STAMP.sub(r"\n\1 \2\n", t))
    return sorted(G.sub("_", l) for l in t.split("\n"))
# one property of a JSON graph that holds the minute of the run, on one line
STAMP = re.compile(r'\s*("pred" : "[^"]*",)\s*("val" : "\d\d:\d\d:\d{4} \d\d:\d\d")\s*\}, \{\s*')
BAN = re.compile(r"^# (?:Annotation Property|Object Property|Data Property|Class|Individual|Datatype)[^:]*: (\S+) \((.*)\)$")
LABELS = None
def import_labels():
    """each label that the repository's own edit file and imports give a term, by the last part of its IRI"""
    global LABELS
    if LABELS is None:
        LABELS = set()
        for f in glob.glob(f"/home/user/small-odk/prist/{repo}/{rel}/imports/*.owl") + glob.glob(f"/home/user/small-odk/prist/{repo}/{rel}/*-edit.owl"):
            for m in re.finditer(r'<owl:AnnotationProperty rdf:about="([^"]*)">(.*?)</owl:AnnotationProperty>', open(f, encoding="utf-8", errors="replace").read(), re.S):
                LABELS |= {(re.split(r"[#/:]", m[1])[-1], l) for l in re.findall(r"<rdfs:label[^>]*>([^<]*)<", m[2])}
            for m in re.finditer(r'^AnnotationAssertion\(rdfs:label <?([^ >]+)>? "((?:[^"\\]|\\.)*)"', open(f, encoding="utf-8", errors="replace").read(), re.M):
                LABELS.add((re.split(r"[#/:]", m[1])[-1], m[2]))
    return LABELS
def timeless(ls):
    """the lines without the minute of the run; two steps that state it in one minute state one thing"""
    t = [CLOCK.sub("\1", l) for l in ls]; return sorted([l for l in t if "\1" not in l] + sorted({l for l in t if "\1" in l}))
def labels_alone(u, v):
    """whether two files, their lines sorted and without the numbers of unnamed nodes, differ in the label of a comment alone"""
    x, y = collections.Counter(u) - collections.Counter(v), collections.Counter(v) - collections.Counter(u)
    m, n = [BAN.match(l) for l in x], [BAN.match(l) for l in y]
    return all(m) and all(n) and sorted(k[1] for k in m) == sorted(k[1] for k in n)
DB = "/home/user/small-odk/databases.tsv"; ROWS = [l.rstrip("\n").split("\t")[:3] for l in open(DB)] if os.path.exists(DB) else []
def one_of_its_labels(c, f):
    """whether two functional-syntax files differ in nothing but the label a comment shows of a term with several"""
    t = []
    for s in ("odk", "om"):
        p = f"/home/user/small-odk/trees/{repo}/{c}.{s}.up/{f}"
        if not os.path.isfile(p) or f.endswith(".gz") or os.path.getsize(p) > 200 << 20: return False
        t.append(open(p, encoding="utf-8", errors="replace").read().split("\n"))
    if len(t[0]) != len(t[1]): return False
    for x, y in zip(*t):
        if x == y: continue
        a, b = BAN.match(x), BAN.match(y)
        if not a or not b or a[1] != b[1]: return False
        for l in (a[2], b[2]):
            if not any(z.startswith("AnnotationAssertion(") and a[1] + ' "' + l.replace('"', '\\"') + '"' in z for z in t[0]) and (re.split(r"[#/:]", a[1].strip("<>"))[-1], l) not in import_labels(): return False
    return True
CLOCK = re.compile(r"\b\d\d:\d\d:\d{4} \d\d:\d\d\b|\b\d{4}-\d\d-\d\d \d\d:\d\d:\d\d,\d{3}\b(?: WARN .* took [\d.]+ seconds)?")
def meta(n): return dict(re.findall(r"(\w+)=(\S+)", open(D + n + ".meta").read().split(" line=")[0]))
RP = "/home/user/small-odk/repeats.tsv"; REPEATS = [l.rstrip("\n").split("\t")[:3] for l in open(RP)] if os.path.exists(RP) else []
cases = sys.argv[2:] or sorted({os.path.basename(m).rsplit(".", 2)[0] for m in glob.glob(D + "*.om.meta")})
for c in cases:
    have = [s for s in ("odk", "odk2", "om") if os.path.exists(D + f"{c}.{s}.meta")]
    if "odk" not in have or "om" not in have: print(repo, c, "only", have); continue
    ya, wa, da = side(c + ".odk"); yb, wb, db = side(c + ".om"); y2, w2, d2 = side(c + ".odk2") if "odk2" in have else ({}, None, set())
    n = {}; rows = []
    # what the comparison before said of a file whose bytes are the same on each side as they were then
    said = {tuple(x.rstrip("\n").split("\t")[i] for i in (1, 4, 5)): x.split("\t")[0] for x in open(D + c + ".tsv").readlines()[1:]} if os.path.exists(D + c + ".tsv") else {}
    for f in sorted(wa | wb | (da ^ db)):
        a, b, r = ya.get(f) if f in wa else None, yb.get(f) if f in wb else None, y2.get(f) if w2 and f in w2 else None
        if f in da ^ db: s = "deleted_odk" if f in da else "deleted_om"
        elif not a or not b:
            s = "only_odk" if a else "only_om"; o = (yb if a else ya).get(f)
            if o and o[2] == (a or b)[2]: s += "_same_bytes"
        elif a[2] == b[2]: s = "same"
        elif w2 is None: s = "differs"
        elif r and r[2] == b[2]: s = "differs_as_reference_2"
        elif r and r[2] != a[2]: s = "differs_reference_too"
        else: s = "differs"
        before = said.get((f, a[2] if a else "", b[2] if b else ""), "")
        if s.startswith("differs") and s != "differs_as_reference_2" and re.search("_same$|_label$|_time$|_repeat$", before): s = re.sub("^differs(_reference_too)?", s, before)
        elif s.startswith("differs") and s != "differs_as_reference_2":
            u = lines(c, "odk", f)
            if u is not None and u == lines(c, "om", f): s += "_lines_same"  # in another order, or with other numbers for unnamed nodes
            elif s == "differs_reference_too" and f.endswith((".tsv", ".txt")) and u and sorted(" ".join(sorted(re.split(r'[\s"|]+', l))) for l in u) == sorted(" ".join(sorted(re.split(r'[\s"|]+', l))) for l in lines(c, "om", f) or []): s += "_values_same"  # the values a query joins, in another order
            elif f.endswith(".info") and u and [l for l in u if not l.startswith("time:")] == [l for l in lines(c, "om", f) if not l.startswith("time:")]: s += "_time"  # when a file was downloaded
            elif u and timeless(u) == timeless(lines(c, "om", f) or []): s += "_time"  # the minute of the run
            elif one_of_its_labels(c, f): s += "_label"  # one of a term's own labels in a comment
            elif u and s == "differs_reference_too" and labels_alone(u, lines(c, "om", f) or []): s += "_label"  # the same, and other numbers for unnamed nodes
            elif s == "differs_reference_too" and f.endswith(".db.gz") and [repo, a[2], b[2]] in ROWS: s += "_rows_same"  # databases.py read both
        # what further runs of the reference's command over the same input wrote: repeats.tsv, a repository, a path and a hash a line
        if s.startswith("differs") and b and [repo, f, b[2]] in REPEATS: s = "differs_as_a_repeat"
        n[s] = n.get(s, 0) + 1
        rows.append([s, f, a[0] if a else "", b[0] if b else "", a[2] if a else "", b[2] if b else "", r[2] if r and s != "same" else ""])
    with open(D + c + ".tsv", "w") as o:
        o.write("state\tpath\todk_size\tom_size\todk_sha256\tom_sha256\todk2_sha256\n"); o.writelines("\t".join(map(str, r)) + "\n" for r in rows)
    m = {s: meta(f"{c}.{s}") for s in have}
    print(f"{repo} {c}: written {len(wa)}/{len(wb)}", n, "|", " ".join(f"{s}: exit {m[s]['exit']} {m[s]['seconds']}s {m[s]['peak_gb']}GB" for s in have))
    for r in rows:
        if r[0] != "same": print("   ", *r[:4])
