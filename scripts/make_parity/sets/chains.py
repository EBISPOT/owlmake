"""Files on the way that rules of their own make, there or not and of each age, in a chain, a fork and beside a target
that needs one itself (#1267). Writes chains.txt."""
import itertools
SHAPES = {
    "chain": ("all: out", ["out: mid", "mid: low", "low: src"], ["mid", "low"]),
    "fork": ("all: out", ["out: mid two", "mid: low", "two: low", "low: src"], ["mid", "two", "low"]),
    "beside": ("all: out own", ["out: mid", "own: low", "mid: low", "low: src"], ["mid", "low", "own"]),
    "ahead": ("all: own out", ["out: mid", "own: low", "mid: low", "low: src"], ["mid", "low", "own"]),
}
LINES = {"both": ".INTERMEDIATE: mid low", "low": ".INTERMEDIATE: low", "mid": ".INTERMEDIATE: mid", "kept": ".SECONDARY: mid low"}
AGES = [None, 500, 250, 50]  # not there, older than src, between src and out, newer than out
out = []
for (shape, (goal, rules, files)), (line, text) in itertools.product(SHAPES.items(), LINES.items()):
    for ages in itertools.product(AGES, repeat=len(files)):
        for src in (400, 150):  # older and newer than out
            there = dict(zip(files, ages))
            name = f"{shape}-{line}-{src}-" + "-".join(str(a or "no") for a in ages)
            body = f"{goal}\n.PHONY: all\n{text}\n" + "".join(f"{r}\n\tcat $^ > $@\n\techo $@ >> log.txt\n" for r in rules)
            case = f"=== {name}\n--- Makefile\n{body}--- src age={src}\nsrc\n--- out age=200\nout\n"
            case += "".join(f"--- {f} age={a}\n{f}\n" for f, a in there.items() if a)
            out.append(case + "--- runs\nall\nall ;; all\n")
open("chains.txt", "w").write("\n".join(out))
print(len(out))
