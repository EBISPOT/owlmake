#!/usr/bin/env python3
"""prtables.py NAME: a table of the pull request, `workflows`, `curation` or `own`, from the runs. A case with many lines of
one kind is a row: its files, seconds and exit statuses are those of all its lines, and its memory is the largest."""
import os, sys, re, collections
sys.path.insert(0, "/home/user/mondo/tools"); import day
M = "/home/user/mondo"; R = f"{M}/runs"
rd = lambda p, d="": open(p).read().strip() if os.path.exists(p) else d
chance = {l.split()[0] for l in open(f"{M}/tools/chance.txt") if l.strip() and not l.startswith("#")}
void = {tuple(l.split()[:2]) for l in open(f"{M}/tools/void.txt")}
W = "GITHUB_ACTION=true IMP=false PAT=false "
T = {
 "workflows": [("main", "`main`, `normalize-mondo-edit`"), ("release", "the release"), ("diff", "`diff`"), ("docs", "`docs`"), ("external", "`external_content`"),
   ("omimgenes", "`omim-genes`"), ("omimgenes-qc", "`omim-genes`, both"), ("subclass", "`subclass`"), ("synonyms", "`synonyms`"), ("obsoletes", "`obsoletes`"),
   ("mergetemplate", "`merge_template`"), ("translations", "`translations`"), ("redundant", "`update-redundant-status`"), ("stats", "`update-stats-mondo-web`, and four targets like its own")],
 "curation": [("cur-edit", "a term added, moved and made obsolete in `mondo-edit.obo`"), ("cur-pattern", "a pattern and its table added"), ("cur-docs", "the same, for the docs"),
   ("cur-table", "a row added to a pattern's table"), ("cur-template", "a template added and one changed"), ("cur-import-11g", "a term asked for in an import"), ("switches", "switches no workflow gives together")],
 "own": [("docs-lines", "the editors' guide"), ("own-made", None), ("own-edit", None), ("own-construct", "`make construct-query-%`"),
   ("own-updates+own-updates-again", "`make update-query-%`"), ("own-reports+own-reports-b+own-reports-long+own-reports-long-b", "`make report-query-%`"), ("own-sources", "`sources/`"), ("own-medgen", "`sources/medgen`")]}
GROUP = {"own-made", "own-edit", "own-construct", "own-updates+own-updates-again", "own-reports+own-reports-b+own-reports-long+own-reports-long-b"}
def files(p): return {r[0]: tuple((r[1:] + ["", ""])[:2]) for r in (l.split("\t") for l in rd(p).split("\n") if l)}
def rows(c):
    n = 0
    while os.path.exists(f"{R}/{c}/odk/out/{n+1}.line") or os.path.exists(f"{R}/{c}/om/out/{n+1}.line"):
        n += 1
        if (c, str(n)) in void: continue
        o = {s: f"{R}/{c}/{s}/out/{n}" for s in ("odk", "om")}
        a, b = files(o["odk"] + ".files"), files(o["om"] + ".files")
        k = collections.Counter()
        for p in a.keys() | b.keys():
            k["only_odk" if p not in b else "only_om" if p not in a else "same" if a[p] == b[p] else "chance" if p in chance else "day" if day.same(c, n, p, a[p], b[p]) else "differs"] += 1
        if rd(o["odk"] + ".exit") == "124": k = collections.Counter(unfinished=1)
        f = lambda s: (rd(o[s] + ".exit", "–"), int(rd(o[s] + ".secs", "0") or 0), int(rd(o[s] + ".mem", "0") or 0) / 1e9)
        yield dict(line=rd(o["odk"] + ".line") or rd(o["om"] + ".line"), a=len(a), b=len(b), k=k, odk=f("odk"), om=f("om"))
def cell(k):
    names = (("chance", "by chance"), ("day", "but for the day"), ("differs", "**differ**"), ("only_odk", "only ODK's"), ("only_om", "only owlmake's"), ("unfinished", "not finished in ODK"))
    return ", ".join([f"{k['same']} same"] + [f"{k[n]} {t}" for n, t in names if k[n]]) if sum(k.values()) else "none written"
def tm(s, g): return f"{s:,} s, {g:.1f} GB" if s or g else "0 s"
def exits(c): return ", ".join(f"{e}" + (f" ({n})" if len(c) > 1 else "") for e, n in sorted(c.items()))
def show(l): return "`" + l.replace("|", "\\|").replace("git checkout -q -- mondo-edit.obo && ", "").replace("timeout 900 ", "").replace("timeout 5400 ", "").replace("timeout 300 ", "") + "`"
out = ["| From | Line | Files written, ODK / owlmake | Compared | Exit, ODK / owlmake | ODK | owlmake |", "|---|---|---|---|---|---|---|"]; tot = collections.Counter()
for c, name in T[sys.argv[1]]:
    L = [r for x in c.split("+") for r in rows(x)]
    for r in L: tot.update(r["k"])
    if c in GROUP:
        k = sum((r["k"] for r in L), collections.Counter()); e = {s: collections.Counter(r[s][0] for r in L) for s in ("odk", "om")}
        what = name or {"own-made": "files and checks only MONDO's rules make", "own-edit": "targets that edit `mondo-edit.obo`"}[c]
        out.append(f"| {what} | {len(L)} lines | {sum(r['a'] for r in L)} / {sum(r['b'] for r in L)} | {cell(k)} | {exits(e['odk'])} / {exits(e['om'])} | {tm(sum(r['odk'][1] for r in L), max(r['odk'][2] for r in L))} | {tm(sum(r['om'][1] for r in L), max(r['om'][2] for r in L))} |")
        continue
    for i, r in enumerate(L):
        out.append(f"| {name if i == 0 else ''} | {show(r['line'])} | {r['a']} / {r['b']} | {cell(r['k'])} | {r['odk'][0]} / {r['om'][0]} | {tm(*r['odk'][1:])} | {tm(*r['om'][1:])} |")
print("\n".join(out)); print("total", dict(tot), file=sys.stderr)
