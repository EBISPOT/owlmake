#!/usr/bin/env python3
"""refs.py REPO CASE: the files that make itself wrote in two ways in its two runs."""
import sys
D = f"/home/user/small-odk/results/{sys.argv[1]}/{sys.argv[2]}"
rd = lambda s: {l.split("\t")[0]: l.rstrip("\n").split("\t")[1:] for l in open(f"{D}.{s}.after")}
a, b = rd("odk"), rd("odk2")
print(len(a), len(b), [f for f in sorted(set(a) | set(b)) if (a.get(f) or [0, 0, 0])[2] != (b.get(f) or [0, 0, 0])[2]])
