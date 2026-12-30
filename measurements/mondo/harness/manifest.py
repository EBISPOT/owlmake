#!/usr/bin/env python3
"""manifest.py TREE STAMP OUT [KEEPDIR]: every file under TREE whose status changed after STAMP (ctime, which
no program can set back), with its size and digest, and every tracked file that is gone. With KEEPDIR a copy
of each written file up to 3 GB is kept there, so a later line cannot take the evidence away."""
import hashlib, os, shutil, subprocess, sys
tree, stamp, out = sys.argv[1:4]
keep = sys.argv[4] if len(sys.argv) > 4 else None
t0 = os.stat(stamp).st_ctime_ns
rows = []
seen = set()
for root, dirs, files in os.walk(tree):
    if root == tree: dirs[:] = [d for d in dirs if d != ".git"]
    for f in files + [d for d in dirs if os.path.islink(os.path.join(root, d))]:
        p = os.path.join(root, f); rel = os.path.relpath(p, tree); seen.add(rel)
        st = os.lstat(p)
        if st.st_ctime_ns <= t0: continue
        if os.path.islink(p): rows.append((rel, "link", os.readlink(p))); continue
        h = hashlib.sha256()
        with open(p, "rb") as fh:
            for c in iter(lambda: fh.read(1 << 20), b""): h.update(c)
        rows.append((rel, st.st_size, h.hexdigest()))
        if keep and st.st_size < 3000 << 20:
            q = os.path.join(keep, rel); os.makedirs(os.path.dirname(q), exist_ok=True); shutil.copyfile(p, q)
for rel in subprocess.run(["git", "-C", tree, "ls-files", "-z"], capture_output=True, check=True).stdout.decode().split("\0"):
    if rel and rel not in seen: rows.append((rel, "gone", ""))
with open(out, "w") as f:
    for r in sorted(rows): f.write("\t".join(map(str, r)) + "\n")
