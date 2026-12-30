#!/usr/bin/env python3
"""slim.py: free disk: of each compared case, the files of 1 MB and more that every side wrote with the same bytes
are removed from trees/ (their sizes and hashes stay in results/). Only what this harness wrote is touched."""
import glob, os
W = "/home/user/small-odk/"; n = 0
for t in glob.glob(W + "results/*/*.tsv"):
    r, c = t.split("/")[-2], os.path.basename(t)[:-4]
    for l in open(t).readlines()[1:]:
        s, f = l.split("\t")[:2]
        if s != "same": continue
        for side in ("odk", "odk2", "om"):
            p = f"{W}trees/{r}/{c}.{side}.up/{f}"
            if os.path.isfile(p) and not os.path.islink(p) and os.path.getsize(p) >= 1 << 20: n += os.path.getsize(p); os.remove(p)
print(f"{n >> 20} MB")
