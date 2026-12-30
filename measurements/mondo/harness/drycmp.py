#!/usr/bin/env python3
"""drycmp.py DIR_A DIR_B: for each target, whether both dry runs end alike and name the same files."""
import re, sys
a, b = sys.argv[1:3]
rd = lambda p: open(p, errors="replace").read()
tok = re.compile(r"[A-Za-z0-9_.~+@%/{}-]+")
import datetime
DAY = datetime.date.today().isoformat()
def names(s):
    out = set()
    # one text for what both say: the day a line's backticks give, a staging file that owlmake writes no
    # differently named copy of, and make's word that a target is up to date
    s = s.replace("`date +%Y-%m-%d`", DAY)
    s = "\n".join(l for l in s.split("\n") if not re.match(r"make(\[\d+\])?: ", l))
    # a line whose own test is false does nothing: `if [ false = true ] && …; then …; fi`
    s = s.replace("\\\n", " ")
    def runs(l):
        m = re.match(r"\s*if ((?:\[ [^\]]*\](?: && )?)+)\s*;?\s*then", l)
        if not m: return True
        for a, b in re.findall(r"\[ (\S+)\s+=\s+(\S+)\s*\]", m.group(1)):
            if a != b: return False
        return True
    s = "\n".join(l for l in s.split("\n") if runs(l))
    for w in tok.findall(s):
        w = w.strip("'\"").rstrip(".")
        if re.search(r"\.[a-z]{2,8}\d?$", w) or "/" in w: out.add(re.sub(r"^\./", "", w))
    return {w for w in out if ".tmp" not in w}
idx = [l.rstrip("\n").split("\t") for l in open(a + "/index")]
n = same = 0
for i, t in idx:
    ea, eb = rd(f"{a}/{i}.exit").strip(), rd(f"{b}/{i}.exit").strip()
    na, nb = names(rd(f"{a}/{i}.out")), names(rd(f"{b}/{i}.out"))
    n += 1
    if ea == eb and na == nb: same += 1; continue
    d1, d2 = sorted(na - nb), sorted(nb - na)
    print(f"{i}\t{t}\texit {ea}/{eb}\tonly make {len(d1)} {d1[:4]}\tonly om {len(d2)} {d2[:4]}\t{rd(f'{b}/{i}.err').strip().splitlines()[-1:]}")
print(f"{same} of {n} alike")
