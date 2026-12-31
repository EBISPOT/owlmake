"""A build that names no target, by what the first rule makes, in which order that is listed, and what of it fails
(#1225, item 1, and #1268). Writes bare.txt. What was made before a failure is what the order shows."""
import itertools
GOALS = {
    "module": "all: imports/a_import.owl", "module-file": "all: imports/a_import.owl f.txt", "file-module": "all: f.txt imports/a_import.owl",
    "mirror": "all: mirror/a.owl", "mirror-module": "all: mirror/a.owl imports/a_import.owl", "file": "all: f.txt",
    "group": "all: grp\ngrp: imports/a_import.owl f.txt\n.PHONY: grp", "group-file": "all: grp h.txt\ngrp: f.txt imports/a_import.owl\n.PHONY: grp",
    "alone-module": None, "alone-mirror": None, "alone-name": None, "alone-file": None}
NEEDS = {"mirror-first": "mirror/a.owl t.txt", "mirror-last": "t.txt mirror/a.owl", "mirror-order-only": "t.txt | mirror/a.owl"}
FAILS = {"nothing": (), "the-list": ("n",), "the-mirror": ("up.ofn",), "the-file": ("g.txt",)}
cases = []
for goal, needs, fails in itertools.product(GOALS, NEEDS, FAILS):
    rules = {
        "module": f"imports/a_import.owl: {NEEDS[needs]}\n\tcat mirror/a.owl t.txt > $@\n\techo $@ >> log.txt\n",
        "mirror": "mirror/a.owl: up.ofn\n\tcp $< $@\n\techo $@ >> log.txt\n",
        "file": "f.txt: g.txt\n\tcp $< $@\n\techo $@ >> log.txt\n",
        "name": "mirror-a: up.ofn\n\tcp up.ofn tmp/mirror-a.owl\n\techo $@ >> log.txt\n.PHONY: mirror-a\n"}
    first = goal[6:] if goal.startswith("alone-") else None
    order = [first] if first else []
    order += [r for r in ("module", "mirror", "file") if r != first]
    head = "" if first else ".PHONY: all\n" + GOALS[goal] + "\n"
    make = "ONT = x\nIMPORTS = a\n" + head + "".join(rules[r] for r in order) + "t.txt: n\n\techo t > $@\n\techo $@ >> log.txt\nh.txt: g.txt\n\tcp $< $@\n\techo $@ >> log.txt\n"
    files = "".join(f"--- {f} age=500\n{f}\n" for f in ("n", "up.ofn", "g.txt") if f not in FAILS[fails])
    files += "".join(f"--- {d}/.keep age=900\n\n" for d in ("mirror", "imports", "tmp"))
    cases.append(f"=== {goal}-{needs}-{fails}\n--- Makefile\n{make}{files}--- runs\nenv:X=1\n-k env:X=1\nenv:X=1 ;; env:X=1\n")
open("bare.txt", "w").write("".join(cases))
