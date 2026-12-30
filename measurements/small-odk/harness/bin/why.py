#!/usr/bin/env python3
"""why.py REPO CASE PATH [SIDE_A SIDE_B] [-n N]: how two sides' copies of one file differ: as they are, with their lines
sorted, and with the numbers of unnamed nodes taken out as well; and the first lines of the difference."""
import argparse, collections, gzip, re
p = argparse.ArgumentParser(); p.add_argument("repo"); p.add_argument("case"); p.add_argument("path"); p.add_argument("sides", nargs="*", default=["odk", "om"]); p.add_argument("-n", type=int, default=12); p.add_argument("-w", type=int, default=200)
a = p.parse_args(); s = a.sides or ["odk", "om"]
def rd(side):
    f = f"/home/user/small-odk/trees/{a.repo}/{a.case}.{side}.up/{a.path}"; b = open(f, "rb").read()
    if f.endswith(".gz"): b = gzip.decompress(b)
    return b.decode("utf-8", "replace").split("\n")
x, y = rd(s[0]), rd(s[1]); print(f"lines {len(x)} {len(y)}; as they are: {'same' if x == y else 'differ'}")
G = re.compile(r"_:genid\w*|genid\w*|_:b\w+|_:B\w+")
def show(u, v, what):
    d1, d2 = collections.Counter(u), collections.Counter(v); m, q = d1 - d2, d2 - d1
    print(f"{what}: only {s[0]} {sum(m.values())}, only {s[1]} {sum(q.values())}"); return m, q
m, q = show(x, y, "as sets of lines")
if m or q:
    g = lambda z: [G.sub("_", l) for l in z]; m2, q2 = show(g(x), g(y), "with unnamed nodes as one"); m, q = (m2, q2) if (m2 or q2) else (m, q)
for l in list(m)[: a.n]: print("  <", l[: a.w])
for l in list(q)[: a.n]: print("  >", l[: a.w])
if not m and not q and x != y:
    i = next(i for i, (k, l) in enumerate(zip(x, y)) if k != l); print("first line in another place:", i + 1); print("  <", x[i][: a.w]); print("  >", y[i][: a.w])
