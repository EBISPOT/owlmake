#!/usr/bin/env python3
"""slim.py: free disk: of each compared case, the files of 1 MB and more that every side wrote with the same bytes,
or whose difference is explained and does not depend on the clock once make has run twice, are removed from trees/.
Their sizes, hashes and states stay in results/, where compare.py finds them. Only what this harness wrote is touched."""
import glob, os, re
W = "/home/user/small-odk/"; n = 0
for t in glob.glob(W + "results/*/*.tsv"):
    r, c = t.split("/")[-2], os.path.basename(t)[:-4]
    # a case that is running, or was run again since it was compared, is left as it is
    if any(os.path.isdir(f"{W}trees/{r}/{c}.{side}") for side in ("odk", "odk2", "om")): continue
    if any(not os.path.exists(m) or os.path.getmtime(m) > os.path.getmtime(t) for m in (f"{W}results/{r}/{c}.odk.meta", f"{W}results/{r}/{c}.om.meta")): continue
    if os.path.exists(W + f"results/{r}/{c}.odk2.meta") is False: twice = False
    else: twice = os.path.getmtime(W + f"results/{r}/{c}.odk2.meta") < os.path.getmtime(t)
    for l in open(t).readlines()[1:]:
        s, f = l.split("\t")[:2]
        if s != "same" and not (twice and re.search("_same$|_label$|_repeat$|_reference_2$", s)): continue
        for side in ("odk", "odk2", "om"):
            p = f"{W}trees/{r}/{c}.{side}.up/{f}"
            if os.path.isfile(p) and not os.path.islink(p) and os.path.getsize(p) >= 1 << 20: n += os.path.getsize(p); os.remove(p)
print(f"{n >> 20} MB")
