#!/usr/bin/env python3
"""page.py: measurements/small-odk.md of the checkout, from page.in, notes.in and table.md (which table.py writes)."""
import ast, os, re, subprocess
W = "/home/user/small-odk/"; t = open(W + "table.md").read().rstrip("\n").split("\n")
tot = ast.literal_eval(re.match(r"\{.*?\}", t[-1])[0]); rows = t[2:-1]; n = len({r.split("|")[1].split()[0] for r in rows})
x = open(W + "extra.md").read().rstrip("\n").split("\n"); cell = lambda r, i: [c.strip() for c in r.split("|")][i]
ex = [sum(int(cell(r, i)) for r in x) for i in (4, 5, 6, 8)]; exf = sum(max(map(int, cell(r, 3).split(" / "))) for r in x)
dev = subprocess.run(["git", "-C", "/home/user/owlmake", "merge-base", "HEAD", "origin/dev"], capture_output=True, text=True).stdout[:8]
b = subprocess.run(["sha256sum", W + "om/om"], capture_output=True, text=True).stdout[:12]; head = os.readlink(W + "om/om")[3:]
def commits():
    used = {l.split("\t")[6] for l in open("/home/user/owlmake/measurements/small-odk/results/runs.tsv").readlines()[1:]} - {""}
    c = [l.split() for l in open(W + "commits.tsv")]
    assert used <= {x[0] for x in c}, used - {x[0] for x in c}
    count = lambda x: sum(r.rstrip().endswith(f"`{x}` |") for r in rows + W_EXTRA)
    return "  | Commit | Binary | dev it holds | Rows |\n  |---|---|---|---|\n" + "\n".join(f"  | `{y}` | `{b}…` | `{d}` | {count(y)} |" for b, y, d in c if b in used)
W_EXTRA = x
files = sum(v for k, v in tot.items() if k != "plugin")
s = open(W + "page.in").read()
for k, v in {"@N@": str(n), "@DEV@": dev, "@EXTRA@": "\n".join(t[:2] + x),
             "@EXTRATOTAL@": f"{len(x)} lines over {len({cell(r, 1) for r in x})} repositories, and {exf:,} files. {ex[0]:,} are the same bytes, {ex[1]} differ by chance, {ex[2]} hold a time, and {ex[3]} {'differs' if ex[3] == 1 else 'differ'} because of owlmake.", "@TABLE@": "\n".join(t[:-1]), "@BINARY@": f"`{b}…`, built from `{head}`", "@PLUGIN@": str(tot.get("plugin", 0)),
             "@EXTRANOTE@": open(W + "extranote.in").read().rstrip("\n"), "@COMMITS@": commits(), "@NOTES@": open(W + "notes.in").read().rstrip("\n"),
             "@TOTAL@": f"{len(rows)} lines over {n} repositories, and {files:,} files that either side wrote. {tot['same']:,} are the same bytes, "
                        f"{tot.get('chance', 0)} differ by chance, {tot.get('time', 0)} hold a time, {tot.get('again', 0)} were written by owlmake alone with the bytes they had, "
                        f"{tot.get('tool', 0)} differ because ROBOT is wrong, and {tot.get('look', 0)} because of owlmake."}.items(): s = s.replace(k, v)
assert "@" not in re.sub(r"`[^`]*`", "", s), re.findall(r"@\w+@", s)
open("/home/user/owlmake/measurements/small-odk.md", "w").write(s); print(n, len(rows), tot)
