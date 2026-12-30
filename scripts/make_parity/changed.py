#!/usr/bin/env python3
"""changed.py OLD NEW — two outputs of compare.py over one set: what NEW lost, gained, and still has otherwise"""
import re, sys
from collections import Counter
def read(path):
    case, runs = None, {}
    for line in open(path):
        if line.startswith("== "): case = line[3:].strip()
        m = re.match(r"  (['\"].*['\"]) (om|alone): (\w+)", line)
        if m: runs[case, m[1], m[2]] = m[3]
    return runs
old, new = read(sys.argv[1]), read(sys.argv[2])
lost = [k for k in old if old[k] == "ok" and new.get(k) != "ok"]
gained = [k for k in new if new[k] == "ok" and old.get(k) != "ok"]
print("lost", len(lost), lost[:6]); print("gained", len(gained))
for run, n in Counter(k[1] for k, v in new.items() if v != "ok").most_common(20): print(n, run)
