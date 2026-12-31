#!/usr/bin/env python3
"""The small Makefiles that `build_run_values.py` builds, by set: what a run names on its command line,
has in its environment and asks for.

A case is `{id, files, runs}`: `files` maps a path to what it holds, the Makefile among them, and a run
is `{args, env}`. What a set makes is the same in every run.
"""
import itertools

SRC = {f"{n}.src": f"src {n}\n" for n in "abc"}
DATA = {f"data/{n}.txt": f"data {n}\n" for n in "ab"}
TEXTS = {f"{n}.txt": f"{n}\n" for n in "abc"}


def of(*args, **env):
    return {"args": list(args), "env": env}


def one_file():
    """Two needs of a target that may be one file (#1227): each automatic variable and function of them,
    by where the name comes from and by how the files are made."""
    needs = {
        "x-b": "$(X).txt b.txt", "b-x": "b.txt $(X).txt", "x-y": "$(X).txt $(Y).txt", "a-x-b": "a.txt $(X).txt b.txt",
        "x|b": "$(X).txt | b.txt", "b|x": "b.txt | $(X).txt", "c|x-b": "c.txt | $(X).txt b.txt",
        "x-b-b": "$(X).txt b.txt b.txt", "dir": "$(D)/a.txt a.txt b.txt", "dot-x": "./$(X).txt b.txt",
        "x-list": "$(X).txt $(wildcard data/*.txt)", "list-of-x": "$(wildcard $(D)/*.txt) b.txt",
        "x-x": "$(X).txt $(X).txt b.txt", "list": "$(L)", "list-b": "$(L) b.txt",
    }
    of_a_pattern = {"x-b": "$(D)/%.txt data/%.txt", "own": "%.txt b.txt", "x-own": "$(X).txt %.txt", "own|x": "%.txt | $(X).txt"}
    recipes = {
        "^": "cat $^ > $@", "+": "cat $+ > $@", "?": 'echo "$?" > $@', "|": 'echo "[$|]" > $@',
        "filter": "cat $(filter %.txt,$^) > $@", "words": 'echo "$(words $^)" > $@', "word2": 'echo "$(word 2,$^)" > $@',
        "prefix": 'echo $(addprefix -i ,$^) > $@', "notfirst": 'echo "$(filter-out $<,$^)" > $@',
        "rest": 'echo "$(wordlist 2,9,$^)" > $@', "foreach": 'echo "$(foreach f,$^,-i $(f))" > $@',
        "F": 'echo "$(^F) $(^D)" > $@', "patsubst": 'echo "$(patsubst %.txt,<%>,$^)" > $@',
        "loop": 'for f in $^; do echo $$f; done > $@',
        "test": 'if [ "$(words $^)" = 1 ]; then echo one; else echo more; fi > $@', "plain": 'cat $(X).txt b.txt > $@',
        "paste": "paste -d, $^ > $@", "sort": "cat $(sort $^) > $@",
    }
    one, other = "X = b\nY = b\nD = .\nL = b.txt b.txt\n", "X = a\nY = c\nD = data\nL = a.txt\n"
    given = {
        "def": other.replace(" = ", " ?= "),
        "set": other,
        "half": f"S ?= n\nifeq ($(S),y)\n{one}else\n{other}endif\n",
        "switch": f"IMP = true\nifeq ($(IMP),false)\n{one}else\n{other}endif\n",
    }
    made = {"there": "", "rule": "a.txt b.txt c.txt:\n\techo made $@ > $@\n", "pattern": "%.txt: %.src\n\tcp $< $@\n"}
    there = {"there": TEXTS | DATA, "rule": DATA, "pattern": DATA | SRC}
    values = {
        "X": ["a", "b", "c"], "Y": ["a", "b", "c"], "D": ["data", ".", "./."],
        "L": ["a.txt", "b.txt", "b.txt b.txt", "a.txt b.txt a.txt", "*.txt", "b.txt *.txt"],
    }

    def runs(how, text):
        names = [v for v in "XYDL" if f"$({v})" in text]
        out = [of()]
        out += {"half": [of("S=y"), of("S=y", "X=b"), of(S="y")], "switch": [of("IMP=false")]}.get(how, [])
        if how in ("def", "set"):
            out += [of(*(f"{v}={c}" for v, c in zip(names, them))) for them in itertools.product(*(values[v] for v in names))]
        if how == "def":
            out += [of(**dict(zip(names, them))) for them in itertools.product(*(values[v][1:3] for v in names))]
        return [run for n, run in enumerate(out) if run not in out[:n]]

    for (dk, d), (nk, n), (rk, r), mk in itertools.product(given.items(), needs.items(), recipes.items(), made):
        if rk != "plain" or "$(X)" in n:
            files = {**there[mk], "Makefile": f"{d}out.txt: {n}\n\t{r}\n{made[mk]}"}
            yield {"id": f"{dk}/{nk}/{rk}/{mk}", "files": files, "runs": runs(dk, n)}
    for (dk, d), (nk, n), (rk, r), mk in itertools.product(given.items(), of_a_pattern.items(), recipes.items(), made):
        if rk != "plain":
            files = {**there[mk], "Makefile": f"{d}all: a.out b.out\n%.out: {n}\n\t{r}\n{made[mk]}"}
            yield {"id": f"{dk}/pat-{nk}/{rk}/{mk}", "files": files, "runs": runs(dk, n)}


def halves():
    """A variable that the halves of a conditional assign, add to or give a default, with and without a
    blank at its end (#1247, #1248), read in several places."""
    above = {"-": "", "?0": "V ?= 0\n", "=0": "V = 0\n", "?0b": "V ?= 0 # none\n"}
    half = {"-": "", "=1": "V = 1\n", "?1": "V ?= 1\n", "+1": "V += 1\n", "=1b": "V = 1 # one\n", "?1b": "V ?= 1 # one\n"}
    other = {"-": "", "=2": "V = 2\n", "?2": "V ?= 2\n", "+2": "V += 2\n", "=1b": "V = 1 # one\n", "?1b": "V ?= 1 # one\n"}
    tested = "\nW = one\nelse\nW = other\nendif\n"
    tests = {"-": "", "ifdef": f"ifdef V{tested}", "eq1": f"ifeq ($(V),1){tested}"}
    read = {
        "recipe": 'out.txt:\n\techo "w=$(W) v=$(V)." > $@\n',
        "need": 'out.txt: $(V).in\n\techo "w=$(W)" > $@\n0.in 1.in 2.in 3.in .in 1 2 3 0:\n\techo $@ > $@\n',
        "target": 'all: out.txt t$(V).txt\nout.txt:\n\techo "w=$(W)" > $@\n'
                  't0.txt t1.txt t2.txt t3.txt t.txt .txt 1.txt 2.txt 3.txt 1 2 3 t0 t1 t2 t3:\n\techo $@ > $@\n',
        "w": 'out.txt:\n\techo "w=$(W)" > $@\n',
    }
    of_v = [of(), *(of(f"V={v}") for v in "0123"), *(of(V=v) for v in ("1", "2", "3", "0", "1 "))]
    runs = [{"args": x["args"] + v["args"], "env": x["env"] | v["env"]} for x in (of(), of("X=a"), of(X="a")) for v in of_v]
    for (ak, a), (hk, h), (ok, o), (ck, c), (rk, r) in itertools.product(above.items(), half.items(), other.items(), tests.items(), read.items()):
        if rk != "w" or ck != "-":
            text = f"X ?= z\n{a}ifeq ($(X),a)\n{h}else\n{o}endif\n{c}{r}"
            yield {"id": f"{ak}/{hk}/{ok}/{ck}/{rk}", "files": {"Makefile": text}, "runs": runs}


def origin():
    """`$(origin V)` and `$(MAKECMDGOALS)` in each place a Makefile uses them (#1260), over the ways a
    variable comes by a value."""
    gives = {
        "none": "", "?=": "V ?= 1\n", "=": "V = 1\n", "+=": "V += 1\n", "?=+=": "V ?= 1\nV += 2\n", "override": "override V = 1\n",
        "?=late": None, "half": "ifeq ($(Y),1)\nV = 1\nendif\n", "target": "out.txt: V = 1\n", "target?=": "out.txt: V ?= 1\n",
        "?=cmd": "V ?= `echo x`\n",
    }
    uses = {
        "recipe": 'out.txt:\n\techo "o=$(origin V) v=$(V)" > $@\n',
        "ifeq-undefined": 'ifeq ($(origin V),undefined)\nW = u\nelse\nW = d\nendif\nout.txt:\n\techo "$(W)" > $@\n',
        "ifeq-file": 'ifeq ($(origin V),file)\nW = f\nelse\nW = other\nendif\nout.txt:\n\techo "$(W) v=$(V)" > $@\n',
        "ifeq-cl": 'ifeq ($(origin V),command line)\nout.txt:\n\techo cl > $@\nelse\nout.txt:\n\techo not > $@\nendif\n',
        "ifneq-env": 'ifneq ($(origin V),environment)\nV = 5\nendif\nout.txt:\n\techo "v=$(V)" > $@\n',
        "set-if-undefined": 'ifeq ($(origin V),undefined)\nV = 5\nendif\nout.txt:\n\techo "v=$(V) o=$(origin V)" > $@\n',
        "filter": 'ifneq ($(filter file undefined,$(origin V)),)\nW = own\nelse\nW = run\nendif\nout.txt:\n\techo "$(W)" > $@\n',
        "if": 'W = $(if $(filter command,$(origin V)),cl,no)\nout.txt:\n\techo "$(W)" > $@\n',
        "now": 'W := $(origin V)\nout.txt:\n\techo "$(W)" > $@\n',
        "name": 'out.txt: $(subst $(_) ,_,$(origin V)).in\n\tcat $< > $@\n%.in:\n\techo $@ > $@\n',
        "error": 'ifeq ($(origin V),file)\n$(error say V)\nendif\nout.txt:\n\techo "v=$(V)" > $@\n',
        "submake": 'all:\n\t$(MAKE) out.txt V=2\nout.txt:\n\techo "o=$(origin V)" > $@\n',
        "both": 'ifeq ($(origin V)$(origin X),filefile)\nW = both\nelse\nW = not\nendif\nX ?= 1\nout.txt:\n\techo "$(W)" > $@\n',
    }
    runs = [of(), of("V=1"), of("V=2"), of(V="1"), of(V="3"), of("V="), of(V=""), of("V=2", V="3"), of("Y=1"), of("Y=1", "V=1"), of("Y=1", V="1")]
    for (gk, g), (uk, u) in itertools.product(gives.items(), uses.items()):
        first = "all: out.txt\n" if gk.startswith("target") and uk != "submake" else ""
        yield {"id": f"{gk}/{uk}", "files": {"Makefile": u + "V ?= 1\n" if g is None else first + g + u}, "runs": runs}
    goals = {
        "filter": 'ifneq ($(filter rel,$(MAKECMDGOALS)),)\nifeq ($(origin D),file)\n$(error rel needs D)\nendif\nendif\n',
        "filterout": 'ifneq ($(filter-out clean,$(MAKECMDGOALS)),)\nW = more\nelse\nW = clean\nendif\n',
        "eq": 'ifeq ($(MAKECMDGOALS),rel)\nW = rel\nelse\nW = no\nendif\n',
        "find": 'ifneq (,$(findstring el,$(MAKECMDGOALS)))\nW = has\nendif\n',
        "text": 'W = $(MAKECMDGOALS) $(origin MAKECMDGOALS)\n', "empty": 'ifeq ($(MAKECMDGOALS),)\nW = none\nendif\n',
        "ifdef": 'ifdef MAKECMDGOALS\nW = some\nendif\n',
    }
    asked = ("", "all", "rel", "rel D=1", "clean", "clean all", "a.txt", "sub", "D=1")
    for k, g in goals.items():
        text = (f'D ?= `echo d`\nall: a.txt\n{g}a.txt:\n\techo "a $(W) $(D)" > $@\nrel: a.txt\n\techo "rel $(W)" > rel.txt\n'
                'clean:\n\techo "clean $(W)" > c.txt\nsub:\n\t$(MAKE) rel D=9\n')
        yield {"id": f"goals/{k}", "files": {"Makefile": text}, "runs": [of(*a.split(), **e) for a in asked for e in ({}, {"D": "7"})]}


def lists():
    """A list a run fills, counted, filtered and asked for one of its names (#1248)."""
    recipes = {
        "words": 'echo "$(words $^)" > out', "first": 'echo "$(firstword $^)" > out', "last": 'echo "$(lastword $^)" > out',
        "words2": 'echo "$(words $^) $(firstword $^) $^" > out', "wordsplus": 'echo "$(words $+)" > out',
        "test": 'if [ $(words $^) -gt 1 ]; then cat $^ > out; else echo one > out; fi', "cat": 'cat $^ > out',
        "notdir": 'echo $(notdir $^) > out', "wordn": 'echo $(word 2 $^) > out', "wordsv": 'echo $(words $(TSV)) > out',
        "q": 'echo $? $(words $?) > out',
    }
    needs = {
        "plain": "$(TSV)", "filter": "$(filter %.txt,$(TSV))", "filterout": "$(filter-out b.txt,$(TSV))",
        "outskip": "$(filter-out $(SKIP),$(TSV))", "filter2": "$(filter a% $(KEEP),$(TSV))", "sort": "$(sort $(TSV))",
    }
    given = {"empty": "TSV =\n", "none": "", "one": "TSV = b.txt\n"}
    values = ("a.txt", "a.txt b.txt", "b.txt a.txt b.txt c.dat", "c.dat", "", "*.txt")
    runs = [of("all"), *(of("all", f"TSV={v}") for v in values)]
    runs += [of("all", "TSV=a.txt b.txt", "SKIP=a.txt"), of("all", "TSV=a.txt b.txt", "KEEP=b.txt"), of("all", TSV="a.txt b.txt")]
    files = {"a.txt": "A\n", "b.txt": "B\n", "c.dat": "C\n"}
    for (h, ht), (n, nt), (r, rt) in itertools.product(given.items(), needs.items(), recipes.items()):
        text = f"SKIP = b.txt\nKEEP = b.txt\n{ht}all: {nt}\n\t{rt}\n%.dat:\n\techo $@ > $@\n"
        yield {"id": f"{h}/{n}/{r}", "files": {"Makefile": text, **files}, "runs": runs}


def added_to():
    """A default that a line adds to, by whether a conditional tests it and a recipe reads it (#1248)."""
    defaults = {"?0": "V ?= 0\n", "?0b": "V ?= 0 # b\n", "?e": "V ?=\n", "-": ""}
    adds = {
        "+2": "V += 2\n", "+2+3": "V += 2\nV += 3\n", "+1/x": "ifeq ($(X),a)\nV += 1\nendif\n",
        "+1/+2": "ifeq ($(X),a)\nV += 1\nelse\nV += 2\nendif\n", "+U": "U = u\nV += $(U)\n", "+=e": "V +=\n",
    }
    tested = "\nW = one\nelse\nW = other\nendif\n"
    tests = {"eq1": f"ifeq ($(V),1){tested}", "eq02": f"ifeq ($(V),0 2){tested}", "ifdef": f"ifdef V{tested}",
             "strip": f"ifeq ($(strip $(V)),2){tested}", "-": "W = w\n"}
    made = "%.in:\n\techo $@ > $@\n"
    read = {
        "recipe": 'out.txt:\n\techo "w=$(W) v=$(V)" > $@\n', "none": 'out.txt:\n\techo "w=$(W)" > $@\n',
        "need": 'out.txt: $(addsuffix .in,$(V))\n\techo "w=$(W)" $^ > $@\n' + made,
        "both": 'out.txt: $(addsuffix .in,$(V))\n\techo "w=$(W) v=$(V)" $^ > $@\n' + made,
    }
    runs = [of(), of("V=1"), of("V=0 2"), of("V="), of("V=2"), of("V=0"), of("X=a"), of("X=a", "V=1")]
    runs += [run for v in ("1", "0", "", "2") for run in (of(V=v), of("X=a", V=v))]
    for (d, dt), (a, at), (t, tt), (r, rt) in itertools.product(defaults.items(), adds.items(), tests.items(), read.items()):
        yield {"id": f"{d}/{a}/{t}/{r}", "files": {"Makefile": "X ?= z\n" + dt + at + tt + rt}, "runs": runs}


def robot_merge():
    """What `robot merge` is given of the files a target needs, two of which may be one (#1227)."""
    def ontology(c):
        return (f"Prefix(owl:=<http://www.w3.org/2002/07/owl#>)\nOntology(<http://x.org/{c}>\nDeclaration(Class(<http://x.org/{c.upper()}>))\n"
                f'AnnotationAssertion(<http://www.w3.org/2000/01/rdf-schema#label> <http://x.org/{c.upper()}> "{c}")\n)\n')
    needs = {"xb": "$(X).ofn b.ofn", "bx": "b.ofn $(X).ofn", "xy": "$(X).ofn $(Y).ofn c.ofn", "pat": None}
    recipes = {
        "prefix": "robot merge $(addprefix -i ,$^) -o $@", "foreach": "robot merge $(foreach f,$^,-i $(f)) convert -f ofn -o $@",
        "first": "robot merge -i $< annotate --ontology-iri http://x.org/n$(words $^) -o $@", "plus": "robot merge $(addprefix -i ,$+) -o $@",
        "newer": "robot merge $(addprefix -i ,$?) -o $@", "rest": "robot merge -i $< $(addprefix -i ,$(filter-out $<,$^)) -o $@",
    }
    runs = [of(), of("X=b"), of("X=c"), of("X=b", "Y=b"), of("Y=a"), of(X="b")]
    for (n, nt), (r, rt) in itertools.product(needs.items(), recipes.items()):
        rule = f"out.ofn: {nt}\n\t{rt}\n" if nt else f"all: a.out.ofn b.out.ofn\n%.out.ofn: $(X).ofn %.ofn\n\t{rt}\n"
        files = {f"{c}.ofn": ontology(c) for c in "abc"}
        yield {"id": f"{n}/{r}", "files": {"Makefile": "X ?= a\nY ?= b\n" + rule, **files}, "runs": runs}


def script_shell():
    """The Makefiles of the other sets, with a script of the repository's as the shell of the recipes (#1260). It
    leaves a line in `calls.txt` for each one it is given, so a build that carries out one itself leaves fewer. Each
    7th of the large sets."""
    stamp = '#!/bin/sh\necho line >> calls.txt\nshift\nsh -c "$*"\n'
    of_sets = {"one-file": (one_file, 7), "halves": (halves, 28), "origin": (origin, 1), "lists": (lists, 1), "added-to": (added_to, 28)}
    for name, (of_set, every) in of_sets.items():
        for case in list(of_set())[::every]:
            files = {**case["files"], "stamp.sh": stamp}
            files["Makefile"] = "SHELL = sh ./stamp.sh\n" + files["Makefile"]
            yield {**case, "id": f"{name}/{case['id']}", "files": files}


def mirror_recipes():
    """What the recipe of a mirror reads (#1260): a command and a variable in each place of a line, by which rule makes
    the mirror and by where the variable has its value from. `log.txt` holds what the recipe read."""
    rules = {
        "own": "mirror/ro.owl: up/ro.owl\n{}", "pattern": "mirror/%.owl: up/%.owl\n{}",
        "chain": "mirror/%-dl.owl: up/%.owl\n\tcp $< $@\n\techo b >> up/n.txt\nmirror/%.owl: mirror/%-dl.owl\n{}",
        "staged": "MIR = true\nTMPDIR = tmp\nifeq ($(MIR),true)\n.PHONY: mirror-ro\nmirror-ro:\n\tmkdir -p tmp && cp up/ro.owl tmp/mirror-ro.owl\n{}"
                  "mirror/%.owl: mirror-%\n\tif cmp -s $(TMPDIR)/mirror-$*.owl $@; then echo same; else cp $(TMPDIR)/mirror-$*.owl $@; fi\nendif\n",
        "tests-mir": "MIR = true\nmirror/ro.owl: up/ro.owl\n\tif [ $(MIR) = true ]; then echo on >> log.txt; fi\n{}",
    }
    gives = {
        "?=": "V ?= 1\n", "=": "V = 1\n", "?=ref": "U ?= 1\nV ?= $(U)x\n", "?=cmd": "V ?= `cat up/n.txt | wc -l | tr -d ' '`\n",
        ":=shell": "V := $(shell cat up/n.txt)\n", "=shell": "V = $(shell cat up/n.txt up/n.txt)\n", "none": "",
        "half": "ifeq ($(W),1)\nV = 5\nelse\nV ?= 1\nendif\n",
    }
    reads = {
        "text": '\techo "v=$(V)" >> log.txt\n', "words": "\techo $(V) and $(words $(V)) >> log.txt\n",
        "test": '\tif [ "$(V)" = 1 ]; then echo one >> log.txt; else echo more >> log.txt; fi\n',
        "command": '\techo "$(shell cat up/n.txt | tr a-z A-Z) $(V)" >> log.txt\n', "nested": '\techo "$(shell echo $(V)-$(shell cat up/n.txt))" >> log.txt\n',
        "later": '\techo c >> up/n.txt\n\techo "$(shell wc -l < up/n.txt | tr -d \' \') `wc -l < up/n.txt | tr -d \' \'` $(V)" >> log.txt\n',
        "may-fail": "\t-cat $(V) >> log.txt\n", "stem": '\techo "$(shell echo $(@F) | cut -c1-2) $(V)" >> log.txt\n',
        "names": '\techo "$(words $(wildcard up/*)) $(V)" >> log.txt\n', "two": "ifeq ($(V),2)\n\techo two >> log.txt\nelse\n\techo other $(V) >> log.txt\nendif\n",
    }
    runs = [of(), of("V=2"), of(V="3"), of("V="), of("MIR=false"), of("MIR=false", "V=2"), of("U=4"), of("W=1"), of("W=1", V="3"), of("mirror/ro.owl", "V=2")]
    for (r, rt), (g, gt), (k, kt) in itertools.product(rules.items(), gives.items(), reads.items()):
        makes = "" if r == "staged" else "\tcp $< $@\n"
        text = (f"IMPORTS = ro\n{gt}all: out.txt\nout.txt: imports/ro_import.owl\n\tcat $< > $@\n"
                f"imports/%_import.owl: mirror/%.owl\n\tcat $< > $@\n{rt.format(kt + makes)}")
        yield {"id": f"{r}/{g}/{k}", "files": {"Makefile": text, "up/ro.owl": "ro\n", "up/n.txt": "a\n", "mirror/.keep": "", "imports/.keep": ""}, "runs": runs}


SETS = {"one-file": one_file, "halves": halves, "origin": origin, "lists": lists, "added-to": added_to, "robot-merge": robot_merge,
        "script-shell": script_shell, "mirror-recipes": mirror_recipes}


def cases(name):
    return list(SETS[name]())


if __name__ == "__main__":
    for name in SETS:
        them = cases(name)
        print(f"{name}: {len(them)} Makefiles, {sum(2 * len(c['runs']) for c in them)} builds")
