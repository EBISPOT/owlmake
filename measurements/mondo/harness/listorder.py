"""listorder.py A B: Turtle files compared with the objects of each `,` list put in order"""
import sys
def n(p):
    out = []
    for l in open(p, encoding="utf-8"):
        h, s, t = l.rstrip("\n").partition("  ")
        end = l.rstrip()[-1:]
        out.append(tuple(sorted(l.rstrip(" ;.\n").split(" , ")[0:1] and [x.strip().split("  ")[-1].strip() for x in l.rstrip(" ;.\n").split(" , ")])) + (end,))
    return out
a, b = n(sys.argv[1]), n(sys.argv[2])
print("lines", len(a), len(b), "the same but for the order in a list:", a == b)
