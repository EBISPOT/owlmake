#!/usr/bin/env python3
"""dry_compare.py LIST DIR_ODK DIR_OM: which files the printed recipes name, target by target."""
import re, sys
lst, a, b = sys.argv[1:4]
EXT = re.compile(r"^[\w.+~%@-]*(/[\w.+~%@-]*)*\.(owl|obo|json|ofn|ttl|tsv|txt|csv|rules|dispatch|yaml|yml|md|db|gz|sparql|ru|pl|py|sh|html|xml|xlsx|omn|tmp|nt)$")
def files(p):
    s = open(p, errors="replace").read(); ex = re.findall(r"^EXIT (\d+)$", s, re.M)
    toks = re.split(r"[\s'\"`;&|()<>=,:]+", re.sub(r"https?://\S+", " ", s))
    f = {re.sub(r"^\./", "", t) for t in toks if EXT.match(t)}
    return (ex[-1] if ex else "?"), {x for x in f if "plugins/" not in x and x != "odk.jar"}
same = 0; out = []; left = 0
for i, t in enumerate(l.rstrip("\n") for l in open(lst)):
    n = "%04d" % (i + 1)
    try: ea, fa = files(f"{a}/{n}.txt"); eb, fb = files(f"{b}/{n}.txt")
    except FileNotFoundError: left += 1; continue
    if eb == "?" or ea == "?": left += 1; continue
    if ea == eb and fa == fb: same += 1
    else: out.append((t, n, ea, eb, sorted(fa - fb), sorted(fb - fa)))
print("same", same, "differ", len(out), "not run", left)
g = {}
for t, n, ea, eb, x, y in out: g.setdefault((ea, eb, tuple(x), tuple(y)), []).append(f"{t}#{n}")
for k, v in sorted(g.items(), key=lambda kv: -len(kv[1])): print(len(v), v[:6], "exit", k[0], k[1], "| odk only", list(k[2])[:8], "| om only", list(k[3])[:8])
