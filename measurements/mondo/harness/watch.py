#!/usr/bin/env python3
"""watch.py: as each case is done on both sides, one line of what came of it: `ok`, or what is not alike and not known chance.
Cases reported are kept in tools/reported (case, the owlmake binary)."""
import os, subprocess, time, sys
M = "/home/user/mondo"; R = f"{M}/runs"; seen = f"{M}/tools/reported"
rd = lambda p: open(p).read()
while True:
    known = set(rd(seen).split("\n")) if os.path.exists(seen) else set()
    for c in sorted(os.listdir(R)):
        if not all(os.path.exists(f"{R}/{c}/{s}/done") for s in ("odk", "om")): continue
        key = f"{c} {rd(f'{R}/{c}/om/out/binary')[:12]}"
        if key in known: continue
        out = subprocess.run(["python3", f"{M}/tools/table.py", c], capture_output=True, text=True)
        rows = [r.split(" | ") for r in out.stdout.strip().split("\n") if r]
        bad = []; n = same = chance = days = 0
        for r in rows:
            r = [x.strip("| `") for x in r]
            w = r[1].split(" / "); n += int(w[0]); same += int(r[2]); chance += int(r[4]); days += int(r[10]); e = r[7].split(" / ")
            if int(r[3]) or int(r[5]) or int(r[6]) or e[0] != e[1]: bad.append(f"{r[0][:70]}: differ {r[3]}, only odk {r[5]}, only om {r[6]}, exit {r[7]}")
        line = (f"{c}: {len(rows)} lines, {n} files, {same} same, {chance} chance, {days} but for the day" + ("; ALL OK" if not bad else f"; {len(bad)} NOT ALIKE: " + " || ".join(bad[:4])))
        open(f"{M}/tools/compared.log", "a").write(time.strftime("%T ") + line + "\n")
        new = [b for b in bad if b not in rd(f"{M}/tools/known.txt").split("\n")]  # known.txt: explained already, word for word
        if new: print(line, flush=True)
        open(seen, "a").write(key + "\n")
    time.sleep(15)
