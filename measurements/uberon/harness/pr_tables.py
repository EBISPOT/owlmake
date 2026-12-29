#!/usr/bin/env python3
"""The tables of the pull request, from results/."""
import os, re, sys
W = "/home/user/uberon-work/results/"
IGN = {"src/ontology/Makefile", "src/ontology/uberon.Makefile", "src/ontology/uberon-odk.yaml", "src/ontology/owlmake.yaml", "owlmake.yaml", "src/ontology/diffs/Makefile", "src/ontology/diffs/owlmake.yaml"}
def rd(p): return {l.split("\t")[0]: l.rstrip("\n").split("\t")[2:] for l in open(W + p)}
def side(n):
    x, y = rd(n + ".before"), rd(n + ".after"); return y, {f for f in y if f not in x or x[f] != y[f]} - IGN
def meta(n): return dict(re.findall(r"(\w+)= ?(\S+)", open(W + n + ".meta").read()))
CLOCK = re.compile(r"\.info$|uberon-xrefs-extraction\.txt$|TESTLOG\.log$")
CHANCE = re.compile(r"/tmp/(uberon-edit\.owl|simple_seed\.txt\.2\.tmp|pre_seed\.txt|all_pattern_terms\.txt|uberon-edit-plus-tax-equivs\.owl)$|(human|mouse|xenopus|zebrafish|drosophila|metazoan)-view\.owl$|mirror/merged\.owl$|basic-report\.tsv$|xp-check\.err$|merged_import\.owl$|diff_release_oak\.md$|life-cycle-xrefs\.txt$|uberon-object-properties\.csv$")
def row(label, c, m):
    o = c + ".odk"; m = m + ".om"
    if not all(os.path.exists(W + n + ".meta") for n in (o, m)): return f"| {label} | not there |"
    ya, wa = side(o); yb, wb = side(m); wa -= {f for f in wa if "/plugins/" in f}
    both = wa & wb; same = {f for f in both if ya[f][-1] == yb[f][-1]}; d = both - same
    cl = {f for f in d if CLOCK.search(f)}; ch = {f for f in d - cl if CHANCE.search(f)}; rest = d - cl - ch
    for t, s in (("chance", ch), ("DIFFERENT", rest), ("ONLY ODK", wa - wb), ("ONLY OM", wb - wa)):
        if s: print(f"   {c} {t}: {len(s)} {sorted(s)[:12]}", file=sys.stderr)
    a, b = meta(o), meta(m)
    n = lambda x: f"{x:,}"
    return f"| {label} | {n(len(wa))} / {n(len(wb))} | {n(len(same))} | {len(ch)} | {len(cl)} | {len(rest)} | {len(wa-wb)} / {len(wb-wa)} | {a['exit']} / {b['exit']} | {a['seconds']} s, {a['peak_gb']} GB | {b['seconds']} s, {b['peak_gb']} GB |"
H = "| Line | Written, ODK / owlmake | Same | By chance | Time | Different | Only ODK / owlmake | Exit | ODK | owlmake |\n|" + "---|" * 10
F = "IMP=false MIR=false PAT=false"
LINES = [("`make BRI=false MIR=false PAT=false IMP=false COMP=true uberon-base.owl` (`diff.yml`)", "base", "baseL"),
 ("`make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' GH_ACTION=true BRI=true MIR=false IMP=false test > TESTLOG.log` (`qc.yml`)", "qc", "qcL"),
 ("`make BRI=false MIR=false PAT=false IMP=false subsets/human-view.owl subsets/mouse-view.owl > TESTLOG.log` (`subset_report.yml`)", "subsets", "subsetsL"),
 ("`make allocate-definitive-ids` (`allocate-definitive-ids.yml`)", "allocate", "allocateL"),
 ("`make all_robot_plugins` (`check-modified-inferences.yml`)", "plugins", "pluginsL"),
 ("`make uberon DEPLOY_GH=false` (the release)", "release", "release"),
 ("`make refresh-imports` (the documentation)", "refresh", "refreshH"),
 ("`make MIR=true IMP=true all_local_imports` (the documentation)", "local", "localH")]
CASES = [("a term changed in `uberon-edit.obo`, then `make BRI=false MIR=false PAT=false IMP=false COMP=true uberon-base.owl uberon-base.obo`", "cur_edit", "cur_editH"),
 ("terms UBERON's own checks refuse, then six of those checks with `-k`", "cur_bad", "cur_badH"),
 ("terms added to three import term files, then `make refresh-merged`", "cur_imp", "cur_impH"),
 ("a mapping added to `fbbt.sssom.tsv`, then `make MIR=false IMP=false PAT=false BRI=true tmp/bridges`", "cur_map", "cur_mapH"),
 ("a taxon added to `config/taxa.yaml`, then `make MIR=false IMP=false PAT=false tmp/tax-merges.tsv tmp/bridges`", "cur_taxa", "cur_taxaH"),
 ("a row in a component's template and a query file added to `src/sparql`, then `make components/hra_skeleton.owl reports/uberon-edit-measured.csv`", "cur_tmpl", "cur_tmplH"),
 ("a new DOSDP pattern and table, then `make IMP=false MIR=false BRI=false ../patterns/definitions.owl uberon-base.owl`", "cur_pat2", "cur_pat2H"),
 ("the same with a definition another class has, which the reasoner refuses", "cur_pat", "cur_patH"),
 ("`make COMP=false IMP=false MIR=false PAT=true uberon-base.owl`", "sw_comp", "sw_compH"),
 ("`make COMP=false IMP=false MIR=false PAT=false BRI=true tmp/bridges ../mappings/uberon.sssom.tsv tmp/uberon-edit.owl`", "sw_comp2", "sw_comp2H"),
 ("`make BRI=false MIR=true IMP=false PAT=false components/mappings.owl uberon-base.obo`", "sw_bri", "sw_briH"),
 ("`make PAT=true MIR=false IMP=false BRI=false COMP=false uberon-base.json`", "sw_pat", "sw_patH")]
OWN = [("names, checks, exports and reports: 20 targets", "own_text", "own_text"), ("the parents reports, `reports/stages`, `reports/parts`: 8 targets", "own_parents", "own_parents"),
 ("`uberon-partview.owl uberon-exprview.owl templates markdown`", "own_views", "own_views"), ("`normalise_robot`, `remove_uberon_two_constraints`, `normalize`, `recreate-components`", "own_edit", "own_edit"),
 ("`reports/robot_main_diff.md reports/robot_release_diff.md cl_mondo_merged.owl docs/releases.md`", "own_diff", "own_diff"), ("`uberon-qc`", "own_qc", "own_qc"), ("`clean`, which removes the same 71 files", "own_clean", "own_clean"),
 ("six subsets no release makes", "own_subsets", "own_subsets"), ("`composite-drosophila.owl composite-worm.obo nh-metazoan.obo`", "own_composite", "own_composite")]
for t, l in (("lines", LINES), ("cases", CASES), ("own", OWN)):
    if len(sys.argv) > 1 and t not in sys.argv[1:]: continue
    print(f"\n{H}"); [print(row(*r)) for r in l]
