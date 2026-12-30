#!/usr/bin/env python3
"""snap.py TREE OUT: path, size, mtime_ns, sha256 of every file under TREE (not .git); links by target."""
import hashlib, os, sys
from concurrent.futures import ThreadPoolExecutor
tree, out = sys.argv[1:3]
paths = []
for root, dirs, files in os.walk(tree):
    if root == tree: dirs[:] = [d for d in dirs if d != ".git"]
    for f in files + [d for d in dirs if os.path.islink(os.path.join(root, d))]: paths.append(os.path.join(root, f))
def one(p):
    st = os.lstat(p); rel = os.path.relpath(p, tree)
    if os.path.islink(p): return rel, 0, st.st_mtime_ns, "link:" + os.readlink(p)
    h = hashlib.sha256()
    with open(p, "rb") as fh:
        for c in iter(lambda: fh.read(1 << 20), b""): h.update(c)
    return rel, st.st_size, st.st_mtime_ns, h.hexdigest()
with ThreadPoolExecutor(4) as ex, open(out, "w") as o:
    for r in sorted(ex.map(one, paths)): o.write("\t".join(map(str, r)) + "\n")
