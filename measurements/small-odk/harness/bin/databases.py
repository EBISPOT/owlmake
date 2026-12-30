#!/usr/bin/env python3
"""databases.py REPO CASE [ODKSIDE]: each SQLite database (*.db.gz) that both sides wrote, table by table: the number of
rows on each side, and whether they are the same rows in any order. An unnamed node has another number on each side:
of a table with some, the rows are compared without the numbers as well."""
import gzip, hashlib, os, re, shutil, sqlite3, sys, tempfile
W = "/home/user/small-odk/"; repo, case = sys.argv[1:3]; other = sys.argv[3] if len(sys.argv) > 3 else "om"
A, B = f"{W}trees/{repo}/{case}.odk.up/", f"{W}trees/{repo}/{case}.{other}.up/"
G = re.compile(r"_:[\w-]+|\bgenid\d+|\briog\d+")
def sha(p): return hashlib.file_digest(open(p, "rb"), "sha256").hexdigest()
def rows(path):
    """each table's rows: their number and two sums of the hashes of each, the second without the numbers of unnamed nodes"""
    with tempfile.NamedTemporaryFile(dir=W + "scratch", suffix=".db") as t:
        with gzip.open(path) as z: shutil.copyfileobj(z, t, 1 << 22)
        t.flush(); d = sqlite3.connect(f"file:{t.name}?mode=ro&immutable=1", uri=True); d.text_factory = lambda b: b.decode("utf-8", "replace"); out = {}
        for (name,) in d.execute("select name from sqlite_master where type='table' order by name").fetchall():
            n = x = y = 0
            for r in d.execute(f'select * from "{name}"'):
                s = repr(r); n += 1; h = lambda s: int.from_bytes(hashlib.blake2b(s.encode(), digest_size=16).digest(), "big")
                x = (x + h(s)) % (1 << 128); y = (y + h(G.sub("_", s))) % (1 << 128)
            out[name] = (n, x, y)
        views = sorted(d.execute("select type, name, sql from sqlite_master").fetchall(), key=repr); d.close()
    return out, views
for root, _, fs in os.walk(A):
    for f in sorted(fs, key=lambda f: os.path.getsize(os.path.join(root, f))):
        p = os.path.relpath(os.path.join(root, f), A)
        if not f.endswith(".db.gz") or not os.path.exists(B + p) or "/ontology/" in p: continue
        (a, va), (b, vb) = rows(A + p), rows(B + p); bad = []
        for t in sorted(set(a) | set(b)):
            u, v = a.get(t), b.get(t)
            if u and v and u[1] == v[1]: continue
            bad.append(f"{t}: {u and u[0]} / {v and v[0]} rows" + (", the same but for the numbers of unnamed nodes" if u and v and u[2] == v[2] else ""))
        if va == vb and all(" unnamed" in x for x in bad): open(W + "databases.tsv", "a").write("\t".join([repo, sha(A + p), sha(B + p), p]) + "\n")
        print(p, len(a), "tables,", sum(x[0] for x in a.values()), "rows;", "schema the same;" if va == vb else "SCHEMA DIFFERS;", "; ".join(bad) or "every row the same", flush=True)
