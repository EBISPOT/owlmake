#!/usr/bin/env python3
"""table.py CASE...: rows of the PR's tables. Files proven to differ by chance are listed in tools/chance.txt, one path a line."""
import os, sys
sys.path.insert(0, "/home/user/mondo/tools"); import day
R = "/home/user/mondo/runs"; IGN = ()
chance = {l.split()[0] for l in open("/home/user/mondo/tools/chance.txt") if l.strip() and not l.startswith("#")}
void = {tuple(l.split()[:2]) for l in open("/home/user/mondo/tools/void.txt")}  # lines the machine spoiled, run again in another case
def rd(p, d="–"):
    try: return open(p).read().strip()
    except OSError: return d
def files(c, s, n):
    out = {}
    for l in rd(f"{R}/{c}/{s}/out/{n}.files", "").split("\n"):
        if l: p, z, h = (l.split("\t") + ["", ""])[:3]; out[p] = (z, h)
    return out
for c in sys.argv[1:]:
    n = 1
    while os.path.exists(f"{R}/{c}/odk/out/{n}.line") or os.path.exists(f"{R}/{c}/om/out/{n}.line"):
        if (c, str(n)) in void: n += 1; continue
        a, b = files(c, "odk", n), files(c, "om", n)
        same = [p for p in a if p in b and a[p] == b[p]]; diff = [p for p in a if p in b and a[p] != b[p]]
        on = [p for p in diff if p not in chance and day.same(c, n, p, a[p], b[p])]; diff = [p for p in diff if p not in on]  # the same but for the day of the run
        by = [p for p in diff if p in chance]; oa = [p for p in a if p not in b]; ob = [p for p in b if p not in a]
        g = lambda s: f"{rd(f'{R}/{c}/{s}/out/{n}.secs')} s, {int(rd(f'{R}/{c}/{s}/out/{n}.mem', '0'))/1e9:.1f} GB"
        e = lambda s: rd(f"{R}/{c}/{s}/out/{n}.exit")
        print(f"| `{rd(f'{R}/{c}/odk/out/{n}.line')}` | {len(a)} / {len(b)} | {len(same)} | {len(diff)-len(by)} | {len(by)} | {len(oa)} | {len(ob)} | {e('odk')} / {e('om')} | {g('odk')} | {g('om')} | {len(on)} |")
        for k, l in (("differs", [p for p in diff if p not in chance]), ("only odk", oa), ("only om", ob)):
            for p in l[:12]: print(f"     {k}: {p}", file=sys.stderr)
        n += 1
