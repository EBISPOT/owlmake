"""The name that fetches a mirror writes the mirror itself, whose rule names it and has no recipe (#1219, line 2).
Writes writes.txt. The rules stand outside the switch, in either half of it, or beside a rule of another kind."""
import itertools
NAME = {"writes": "cat up/z.ofn > mirror/z.owl", "stages": "cat up/z.ofn > tmp/mirror-z.owl", "both": "cat up/z.ofn > tmp/mirror-z.owl && cp tmp/mirror-z.owl mirror/z.owl",
        "tests": "if [ $(IMP) = true ]; then cat up/z.ofn > mirror/z.owl; fi", "nothing": None}
RULE = {"alone": "mirror/z.owl: mirror-z\n", "pattern-installs": "mirror/%.owl: mirror-%\n\tif [ -f tmp/mirror-$*.owl ]; then if cmp -s tmp/mirror-$*.owl $@ ; then echo same; else cp tmp/mirror-$*.owl $@; fi; fi\n",
        "touches": "mirror/z.owl: mirror-z\n\techo touched >> log.txt\n", "order-only": "mirror/z.owl: | mirror-z\n"}
OTHER = {"own": "mirror/z.owl: up/z.ofn\n\tcat $< > $@\n", "none": ""}
cases = []
for name, rule, other, place, mir in itertools.product(NAME, RULE, OTHER, ("outside", "else", "then"), ("true", "false")):
    if place == "outside" and (other == "none" or mir == "false"): continue
    fetch = ".PHONY: mirror-z\n" + (f"mirror-z:\n\t{NAME[name]}\n\techo fetched >> log.txt\n" if NAME[name] else "")
    fetch += RULE[rule].replace("tmp/mirror-$*.owl", "$(TMPDIR)/mirror-$*.owl")
    body = {"outside": fetch, "else": f"ifeq ($(MIR),true)\n{OTHER[other]}else\n{fetch}endif\n", "then": f"ifeq ($(MIR),true)\n{fetch}else\n{OTHER[other]}endif\n"}[place]
    make = f"MIR = {mir}\nIMP = true\nIMPORTS = z\nTMPDIR = tmp\nMIRRORDIR = mirror\nall: imports/z_import.owl\nimports/z_import.owl: mirror/z.owl\n\tcp $< $@\n\techo cut >> log.txt\n{body}"
    files = "--- up/z.ofn age=300\nup\n--- mirror/z.owl age=500\nold\n--- imports/z_import.owl age=400\nold module\n--- tmp/.keep age=900\n\n"
    cases.append(f"=== {name}-{rule}-{other}-{place}-{mir}\n--- Makefile\n{make}{files}--- runs\nmirror/z.owl\nMIR=false mirror/z.owl\nMIR=true all\nMIR=false all ;; MIR=false all\nMIR=false mirror-z\nMIR=true mirror-z\n")
open("writes.txt", "w").write("".join(cases))
