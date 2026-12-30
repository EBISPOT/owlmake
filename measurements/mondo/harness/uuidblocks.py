"""uuidblocks.py A B: are two Turtle files one set of blocks once each random urn:uuid is taken out?"""
import re, sys
def blocks(p):
    t = re.sub(r"urn:uuid:[0-9a-f-]{36}", "urn:uuid:X", open(p, encoding="utf-8").read())
    return sorted(x.strip("\n") for x in t.split("\n\n"))
a, b = blocks(sys.argv[1]), blocks(sys.argv[2])
print("blocks", len(a), len(b), "with a uuid", sum("urn:uuid:X" in x for x in a), "equal as a set:", a == b)
from collections import Counter
d1, d2 = Counter(a) - Counter(b), Counter(b) - Counter(a)
print("only in A", sum(d1.values()), "only in B", sum(d2.values()))
for x in list(d1)[:2] + list(d2)[:2]: print("---\n" + x[:400])
