#!/usr/bin/env python3
"""Compare two build trees of one repository checkout, file by file.

Usage: compare_trees.py ODK_TREE ODK_STAMP OM_TREE OM_STAMP LIST_FILES OUT_TSV [EXTRA_LIST ...]

Every file of each tree (outside .git) is timed against its own tree's
checkout stamp: a file newer than the stamp, or one the checkout did not
hold, was written by that side's build.
The comparison set is the union of
  - every file either side wrote,
  - every committed file either side deleted,
  - every name `om make --list-files` printed (relative to src/ontology),
  - the names in any EXTRA_LIST file (one repo-relative path per line).
Nothing else is chosen by hand.

Each path gets one class:
  identical        both sides wrote it, same bytes
  different        both sides wrote it, bytes differ (sizes, first difference)
  odk-only-written ODK wrote it, owlmake left it as checked out (or absent)
  om-only-written  owlmake wrote it, ODK left it as checked out (or absent)
  carried          neither side wrote it; both hold the committed bytes
  absent-both      named by the target list, present on neither side
  deleted-*        a committed file one or both sides removed
"""
import hashlib
import os
import subprocess
import sys


def walk(tree):
    out = {}
    for root, dirs, files in os.walk(tree):
        if root == tree:
            dirs[:] = [d for d in dirs if d != ".git"]
        for f in files:
            p = os.path.join(root, f)
            if os.path.islink(p):
                continue
            rel = os.path.relpath(p, tree)
            st = os.stat(p)
            out[rel] = (st.st_size, st.st_mtime_ns)
    return out


def tracked(tree):
    r = subprocess.run(["git", "-C", tree, "ls-files", "-z"], capture_output=True, check=True)
    return set(x.decode() for x in r.stdout.split(b"\0") if x)


def digest(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def first_difference(a, b):
    """Offset, line number and the two differing lines (truncated)."""
    with open(a, "rb") as fa, open(b, "rb") as fb:
        da, db = fa.read(), fb.read()
    n = min(len(da), len(db))
    i = 0
    step = 1 << 16
    while i < n and da[i:i + step] == db[i:i + step]:
        i += step
    while i < n and da[i] == db[i]:
        i += 1
    line = da[:i].count(b"\n") + 1
    start = da.rfind(b"\n", 0, i) + 1
    ea = da.find(b"\n", i)
    eb = db.find(b"\n", i)
    la = da[start: ea if ea >= 0 else len(da)]
    lb = db[start: eb if eb >= 0 else len(db)]

    def show(x):
        s = x.decode("utf-8", "replace")
        return s if len(s) <= 160 else s[:157] + "..."
    return i, line, show(la), show(lb)


def main():
    odk, odk_stamp, om, om_stamp, list_files, out_tsv = sys.argv[1:7]
    extra = sys.argv[7:]
    sa = os.stat(odk_stamp).st_mtime_ns
    sb = os.stat(om_stamp).st_mtime_ns
    fa, fb = walk(odk), walk(om)
    ta, tb = tracked(odk), tracked(om)
    # A file the checkout did not hold was made by the build, whatever its
    # time: `wget` stamps a download with the server's Last-Modified, which
    # can be older than the checkout.
    written_a = {p for p, (_, m) in fa.items() if m > sa or p not in ta}
    written_b = {p for p, (_, m) in fb.items() if m > sb or p not in tb}
    deleted_a = {p for p in ta if p not in fa}
    deleted_b = {p for p in tb if p not in fb}
    named = set()
    with open(list_files) as f:
        for line in f:
            t = line.strip()
            if not t or "{" in t:
                continue
            named.add(os.path.normpath(os.path.join("src/ontology", t)))
    for e in extra:
        with open(e) as f:
            for line in f:
                t = line.strip()
                if t:
                    named.add(os.path.normpath(t))
    universe = written_a | written_b | deleted_a | deleted_b | named
    rows = []
    for p in sorted(universe):
        a_has, b_has = p in fa, p in fb
        a_w, b_w = p in written_a, p in written_b
        size_a = fa[p][0] if a_has else ""
        size_b = fb[p][0] if b_has else ""
        note = ""
        if not a_has and not b_has:
            if p in deleted_a or p in deleted_b:
                cls = "deleted-both"
            else:
                cls = "absent-both"
        elif not a_has or not b_has:
            if p in deleted_a and not b_has:
                cls = "deleted-both"
            elif p in deleted_a:
                cls = "deleted-odk-only"
            elif p in deleted_b:
                cls = "deleted-om-only"
            elif a_has:
                cls = "odk-only-written" if a_w else "odk-only-present"
            else:
                cls = "om-only-written" if b_w else "om-only-present"
        else:
            same = size_a == size_b and digest(os.path.join(odk, p)) == digest(os.path.join(om, p))
            if a_w and b_w:
                cls = "identical" if same else "different"
            elif a_w:
                cls = "odk-only-written"
                note = "same bytes as om's carried copy" if same else "om carried the committed copy"
            elif b_w:
                cls = "om-only-written"
                note = "same bytes as odk's carried copy" if same else "odk carried the committed copy"
            else:
                cls = "carried" if same else "carried-but-different"
            if not same:
                off, line, la, lb = first_difference(os.path.join(odk, p), os.path.join(om, p))
                note = (note + "; " if note else "") + f"first diff at byte {off}, line {line}: ODK `{la}` | om `{lb}`"
        rows.append((p, cls, size_a, size_b, "named" if p in named else "", note))
    with open(out_tsv, "w") as f:
        f.write("path\tclass\todk_bytes\tom_bytes\tnamed_by_list_files\tnote\n")
        for r in rows:
            f.write("\t".join(str(x).replace("\t", " ").replace("\n", " ") for x in r) + "\n")
    counts = {}
    for r in rows:
        counts[r[1]] = counts.get(r[1], 0) + 1
    print(f"{len(rows)} paths:", ", ".join(f"{k} {v}" for k, v in sorted(counts.items())))


if __name__ == "__main__":
    main()
