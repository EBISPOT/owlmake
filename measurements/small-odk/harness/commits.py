#!/usr/bin/env python3
"""commits.py: commits.tsv, each binary of owlmake's: the first 12 digits of its SHA-256, its commit and the dev that commit holds."""
import subprocess
G = ["git", "-C", "/home/user/owlmake"]
of = {"f69acd1554f4": "e0705799", "ce0858163a86": "dc31f4a7", "5dea1ca7f6b9": "bf8e87ae", "2e6d576e596a": "bbad7810", "a822926aff84": "854367f6",
      "55739ba06d91": "3c7d4308", "bb0df8403a57": "302f51d6", "492d59868c3d": "68667692", "39692ddc0c2f": "3c630830"}
import glob, os
for p in glob.glob("/home/user/small-odk/om/om-*"):
    c = os.path.basename(p)[3:]
    if len(c) == 8: of.setdefault(subprocess.run(["sha256sum", p], capture_output=True, text=True).stdout[:12], c)
run = lambda *a: subprocess.run(G + list(a), capture_output=True, text=True).stdout.strip()
with open("/home/user/small-odk/commits.tsv", "w") as o:
    for b, c in of.items():
        # the newest commit of dev's first-parent line that this one holds
        held = next(d for d in run("rev-list", "--first-parent", "origin/dev").split() if subprocess.run(G + ["merge-base", "--is-ancestor", d, c]).returncode == 0)
        o.write(f"{b}\t{c}\t{held[:8]}\n")
