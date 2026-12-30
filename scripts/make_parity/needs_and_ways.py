#!/usr/bin/env python3
"""The small Makefiles that `beside_make.py` builds, by set.

A case is `{id, makefile, states, runs}`: `states` are the trees it is built in, each a map from a
path to what the file holds and how many seconds old it is, and `runs` the command lines. What a
set makes is the same in every run: the ones drawn at random are drawn from a seed.
"""
import itertools
import random
import sys

UP = {"up.ofn": ("up\n", 3000), "other.ofn": ("other\n", 3000), "b.src": ("b\n", 3000), "tmp/": ("", 0), "mirror/": ("", 0), "imports/": ("", 0)}
OLD = 2000


def inside(switch, text, other=None):
    """`text` inside the conditional that has `switch` on, with `other` in its other half."""
    if switch is None or not text and not other:
        return text
    turned = switch.startswith("!")
    name = switch.lstrip("!")
    middle = f"else\n{other}" if other else ""
    return f"{'ifneq' if turned else 'ifeq'} ($({name}),true)\n{text}{middle}endif\n"


def needs():
    """What a target needs that a switch takes the only rule of (#1218): each kind of thing
    needed, by each place a rule stands in."""
    kinds = {
        "phony": ("n", True, "\techo 'made n' >> log.txt\n"),
        "file": ("n.txt", False, "\techo 'made n' >> log.txt\n\techo n > $@\n"),
        "bare": ("n", True, ""),
    }
    by = {
        "own": "t.txt: {n}\n\techo 'made t' >> log.txt\n\techo t > $@\n",
        "own-no-recipe": "t.txt: {n}\n",
        "own-order-only": "t.txt: | {n}\n\techo 'made t' >> log.txt\n\techo t > $@\n",
        "pattern": "%.txt: {n}\n\techo 'made $@' >> log.txt\n\techo t > $@\n",
        "phony": ".PHONY: t.txt\nt.txt: {n}\n\techo 'made t' >> log.txt\n",
        "mirror": "mirror/a.owl: {n}\n\techo 'made mirror' >> log.txt\n\tcp up.ofn $@\n",
        "mirror-pattern": "mirror/%.owl: {n}\n\techo 'made mirror' >> log.txt\n\tcp up.ofn $@\n",
        "mirror-no-recipe": "mirror/a.owl: {n}\n",
        "mirror-order-only": "mirror/a.owl: up.ofn | {n}\n\techo 'made mirror' >> log.txt\n\tcp up.ofn $@\n",
        "module": "imports/a_import.owl: mirror/a.owl {n}\n\techo 'made module' >> log.txt\n\tcp mirror/a.owl $@\n"
                  "mirror/a.owl: up.ofn\n\tcp $< $@\n",
        "module-order-only": "imports/a_import.owl: mirror/a.owl | {n}\n\techo 'made module' >> log.txt\n\tcp mirror/a.owl $@\n"
                             "mirror/a.owl: up.ofn\n\tcp $< $@\n",
        "module-pattern": "imports/%_import.owl: mirror/%.owl {n}\n\techo 'made module' >> log.txt\n\tcp mirror/a.owl $@\n"
                          "mirror/a.owl: up.ofn\n\tcp $< $@\n",
        "fetch": ".PHONY: mirror-a\nmirror-a: {n}\n\techo 'fetched' >> log.txt\n\tcp up.ofn tmp/mirror-a.owl\n"
                 "mirror/a.owl: mirror-a\n\tcp tmp/mirror-a.owl $@\n",
    }
    by.update({
        "release": "RELEASE_ASSETS = r.owl\nr.owl: {n}\n\techo 'made r' >> log.txt\n\techo r > $@\n",
        "release-behind": "RELEASE_ASSETS = r.owl\nr.owl: t.txt\n\techo 'made r' >> log.txt\n\techo r > $@\n"
                          "t.txt: {n}\n\techo 'made t' >> log.txt\n\techo t > $@\n",
        "on-the-way": "t.txt: b.mid\n\techo 'made t' >> log.txt\n\techo t > $@\n%.mid: %.src {n}\n\techo 'made $@' >> log.txt\n\techo m > $@\n",
        "module-behind": "imports/a_import.owl: mirror/a.owl t.txt\n\techo 'made module' >> log.txt\n\tcp mirror/a.owl $@\n"
                         "mirror/a.owl: up.ofn\n\tcp $< $@\nt.txt: {n}\n\techo 'made t' >> log.txt\n\techo t > $@\n",
        "mirror-behind": "mirror/a.owl: t.txt\n\techo 'made mirror' >> log.txt\n\tcp up.ofn $@\nt.txt: {n}\n\techo 'made t' >> log.txt\n\techo t > $@\n",
    })
    goal = {"own": "t.txt", "pattern": "t.txt", "phony": "t.txt", "module": "imports/a_import.owl", "release": "r.owl", "on-the-way": "t.txt"}
    for switch, value, kind, where, phony_in, half in itertools.product(
        ("MIR", "IMP", "X"), ("true", "false"), kinds, by, (True, False), (True, False)
    ):
        name, is_phony, recipe = kinds[kind]
        if not is_phony and phony_in:
            continue
        if where in ("mirror", "mirror-pattern", "mirror-no-recipe") and kind == "phony":
            name = "mirror-a"
        line = f".PHONY: {name}\n" if is_phony else ""
        rule = f"{name}:\n{recipe}"
        body = inside(switch if half else "!" + switch, rule + (line if phony_in else ""))
        stands = by[where].format(n=name)
        target = next((g for k, g in goal.items() if where.startswith(k)), "mirror/a.owl")
        text = f"{switch} = {value}\nIMPORTS = a\n\n.PHONY: all\nall: {target}\n\n{line if not phony_in else ''}{body}{stands}"
        there = {target: ("old\n", OLD), "mirror/a.owl": ("old\n", OLD)}
        yield {
            "id": f"needs-{switch}={value}-{kind}-{where}-{'in' if phony_in else 'out'}-{'if' if half else 'ifn'}",
            "makefile": text,
            "states": {"none": dict(UP), "there": {**UP, **there}, "there+n": {**UP, **there, name: ("n\n", 2500)}},
            "runs": [[target], [], [f"{switch}=true", target], [f"{switch}=false", target]],
        }


TESTS = {
    None: "{0}",
    "MIR": "if [ $(MIR) = true ]; then {0}; fi",
    "IMP": "if [ $(IMP) = true ]; then {0}; fi",
    "both": "if [ $(MIR) = true ] && [ $(IMP) = true ]; then {0}; fi",
}
INSTALL = ("\tif [ -f $(TMPDIR)/mirror-{s}.owl ]; then if cmp -s $(TMPDIR)/mirror-{s}.owl $@ ; then echo \"Mirror identical, ignoring.\"; "
           "else echo \"Mirrors different, updating.\" && cp $(TMPDIR)/mirror-{s}.owl $@; fi; fi\n")
HEAD = "IMP = {imp}\nMIR = {mir}\nIMPORTS = a\nTMPDIR = tmp\nMIRRORDIR = mirror\n\n.PHONY: all all_imports\nall: all_imports\n\techo 'all' >> log.txt\nall_imports: imports/a_import.owl\n\n"
SWITCHED = [[], ["MIR=false"], ["MIR=true"], ["IMP=false"], ["IMP=true"], ["IMP=true", "MIR=true"], ["IMP=false", "MIR=true"], ["IMP=true", "MIR=false"], ["IMP=false", "MIR=false"]]


def mirror_states():
    mirror, module = {"mirror/a.owl": ("old mirror\n", OLD)}, {"imports/a_import.owl": ("old module\n", OLD - 100)}
    return {"none": dict(UP), "mirror": {**UP, **mirror}, "module": {**UP, **module}, "both": {**UP, **mirror, **module}}


def mirror_makefile(imp, mir, fetch, rule, other, module, lines=""):
    """The Makefile with these rules; each of `fetch`, `rule`, `other` and `module` is a text."""
    return HEAD.format(imp=imp, mir=mir) + lines + fetch + rule + other + module


def fetch_tests():
    """Mirrors whose fetching recipe tests MIR, IMP or both, with each default and each kind of
    `else` (as #1154)."""
    rules = {
        "pattern-install": "$(MIRRORDIR)/%.owl: mirror-%\n" + INSTALL.format(s="$*"),
        "pattern-cp": "$(MIRRORDIR)/%.owl: mirror-%\n\tcp $(TMPDIR)/mirror-$*.owl $@\n",
        "own-cp": "$(MIRRORDIR)/a.owl: mirror-a\n\tcp $(TMPDIR)/mirror-a.owl $@\n",
    }
    others = {"none": None, "pattern-says": "$(MIRRORDIR)/%.owl:\n\t@echo \"Not refreshing $@\"\n", "own-says": "$(MIRRORDIR)/a.owl:\n\t@echo \"Not refreshing $@\"\n"}
    for test, imp, mir, rule, other, module_in in itertools.product(("MIR", "IMP", "both"), ("true", "false"), ("true", "false"), rules, others, (None, "IMP")):
        fetch = ".PHONY: mirror-a\nmirror-a:\n\t" + TESTS[test].format("cp up.ofn $(TMPDIR)/mirror-a.owl") + "\n"
        module = inside(module_in, "imports/a_import.owl: mirror/a.owl\n\tcp $< $@\n\techo 'made $@' >> log.txt\n")
        yield {
            "id": f"fetch-{test}-IMP={imp}-MIR={mir}-{rule}-{other}-{module_in}",
            "makefile": mirror_makefile(imp, mir, fetch, inside("MIR", rules[rule], others[other]), "", module),
            "states": {k: v for k, v in mirror_states().items() if k != "module"},
            "runs": [a + ["all_imports"] for a in SWITCHED] + [["MIR=false", "mirror/a.owl"], ["MIR=true", "mirror/a.owl"], ["-B", "MIR=false", "all_imports"]],
        }


def mirrors(seed=1, n=900):
    """Mirrors and modules drawn at random: where each rule stands, what it needs, what its
    recipe asks, and what the other half of the conditional has."""
    r = random.Random(seed)
    for i in range(n):
        imp, mir = r.choice(("true", "false")), r.choice(("true", "false"))
        where = lambda *more: r.choice((None, None, "MIR", "MIR", "IMP", *more))
        # What fetches the mirror.
        need = r.choice(("", "", "", " up2.ofn"))
        fetch = "mirror-a:" + need + "\n\techo 'fetch' >> log.txt\n\t" + TESTS[r.choice((None, None, "MIR", "IMP", "both"))].format("cp up.ofn $(TMPDIR)/mirror-a.owl") + "\n"
        phony, fetch_in = ".PHONY: mirror-a\n", where("!MIR")
        fetch = phony + inside(fetch_in, fetch) if r.random() < 0.6 else inside(fetch_in, fetch + phony)
        if need:
            fetch += inside(r.choice((None, "MIR", "IMP")), "up2.ofn: up.ofn\n\techo 'made $@' >> log.txt\n\tcp $< $@\n")
        # The mirror's rule.
        form = r.choice(("own", "own", "pattern", "static"))
        head = {"own": "$(MIRRORDIR)/a.owl: ", "pattern": "$(MIRRORDIR)/%.owl: ", "static": "$(MIRRORDIR)/a.owl: $(MIRRORDIR)/%.owl: "}[form]
        stem = "a" if form == "own" else "$*"
        what = r.choice(("cp", "cp", "install", "up", "up-tests", "none", "says"))
        named = "mirror-a" if form == "own" else "mirror-%"
        bodies = {
            "cp": (named, f"\tcp $(TMPDIR)/mirror-{stem}.owl $@\n"),
            "install": (named, INSTALL.format(s=stem)),
            "up": ("up.ofn", "\tcp up.ofn $@\n"),
            "up-tests": ("up.ofn", "\t" + TESTS[r.choice(("MIR", "IMP", "both"))].format("cp up.ofn $@") + "\n"),
            "none": (r.choice((named, "up.ofn")), ""),
            "says": ("", "\t@echo \"Not refreshing $@\"\n"),
        }
        wants, body = bodies[what]
        note = "\techo 'mirror' >> log.txt\n" if body and r.random() < 0.5 else ""
        rule = head + wants + "\n" + body + note
        others = (None, None, None, "$(MIRRORDIR)/%.owl:\n\t@echo \"Not refreshing $@\"\n", "$(MIRRORDIR)/a.owl:\n\t@echo \"Not refreshing $@\"\n",
                  "$(MIRRORDIR)/a.owl: other.ofn\n\tcp $< $@\n", "$(MIRRORDIR)/%.owl: other.ofn\n\tcp $< $@\n", "$(MIRRORDIR)/a.owl: mirror-a\n",
                  "$(MIRRORDIR)/a.owl: mirror-a\n\tcp $(TMPDIR)/mirror-a.owl $@\n", "$(MIRRORDIR)/a.owl: write\n")
        rule_in, other = where(), r.choice(others)
        write = "\n.PHONY: write\nwrite:\n\techo 'write' >> log.txt\n\tcp other.ofn mirror/a.owl\n" if other and "write" in other else ""
        rule = inside(rule_in, rule, other) if rule_in else rule
        # The module's.
        by_name = r.random() < 0.6
        head = "imports/a_import.owl: mirror/a.owl" if by_name else "imports/%_import.owl: mirror/%.owl"
        recipe = r.choice(("cp $< $@", "cp $< $@", "cat $< > $@", TESTS["IMP"].format("cp $< $@")))
        module = inside(r.choice((None, None, None, "IMP")), f"{head}\n\t{recipe}\n\techo 'made $@' >> log.txt\n")
        lines = r.choice(("", "", "", ".PRECIOUS: mirror/a.owl\n", ".PRECIOUS: mirror/%.owl\n", ".SECONDARY: mirror/a.owl\n", ".INTERMEDIATE: mirror/a.owl\n"))
        lines = inside(r.choice((None, None, "MIR", "IMP")), lines)
        args = r.sample(SWITCHED, 5)
        runs = [a + [r.choice(("all_imports", "all_imports", "all", "mirror/a.owl", "imports/a_import.owl"))] for a in args]
        if r.random() < 0.3:
            runs[-1].insert(0, "-B")
        states = mirror_states()
        kept = r.sample(sorted(states), 2)
        yield {
            "id": f"mirrors-{seed}-{i}",
            "makefile": mirror_makefile(imp, mir, fetch, rule, write, module, lines),
            "states": {k: states[k] for k in kept},
            "runs": runs,
        }


CHAIN = {"d": "c", "c": "b", "b": "a"}


def chain(note="\techo 'made $@' >> log.txt\n"):
    return "".join(f"%.{k}: %.{v}\n\tcp $< $@\n{note}" for k, v in CHAIN.items())


def left_copies():
    """An old copy of a file that a line names, there before the run or left by a recipe
    (#1165, #1166): each kind of recipe over the files there and their ages."""
    recipes = {
        "leaves-old-b": "y:\n\tcp f.a f.b\n\ttouch -d '1 hour ago' f.b\n",
        "leaves-new-b": "y:\n\tcp f.a f.b\n",
        "leaves-old-c": "y:\n\tcp f.a f.c\n\ttouch -d '1 hour ago' f.c\n",
        "leaves-nothing": "y:\n",
    }
    lines = {
        "intermediate-b": ".INTERMEDIATE: f.b\n", "intermediate-c": ".INTERMEDIATE: f.c\n", "intermediate-both": ".INTERMEDIATE: f.b f.c\n",
        "secondary-b": ".SECONDARY: f.b\n", "secondary-c": ".SECONDARY: f.c\n", "secondary": ".SECONDARY:\n", "secondary-both": ".SECONDARY: f.b f.c\n",
        "precious-pattern": ".INTERMEDIATE: f.b\n.PRECIOUS: %.b\n", "none": "",
        "listing": ".INTERMEDIATE: $(patsubst %.a,%.b,$(wildcard *.a))\n",
        "listing-inside": "X = true\nifeq ($(X),true)\n.INTERMEDIATE: $(patsubst %.a,%.b,$(wildcard *.a))\nendif\n",
        "intermediate-b-inside": "X = true\nifeq ($(X),true)\n.INTERMEDIATE: f.b\nendif\n",
        "secondary-inside": "X = true\nifeq ($(X),true)\n.SECONDARY:\nendif\n",
        "secondary-inside-off": "X = false\nifeq ($(X),true)\n.SECONDARY:\nendif\n",
    }
    ages = {"no": None, "old": 300, "new": 100}
    for line, recipe in itertools.product(lines, recipes):
        states = {}
        for b, c, d in itertools.product(ages, ages, ages):
            files = {"f.a": ("a\n", 200)}
            for name, age in zip(("f.b", "f.c", "f.d"), (b, c, d)):
                if ages[age] is not None:
                    files[name] = (f"there {name}\n", ages[age] - {"f.b": 0, "f.c": 10, "f.d": 20}[name])
            states[f"b={b},c={c},d={d}"] = files
        runs = [["y", "x"], ["x"]]
        if "inside" in line:
            runs.append(["y", "x", "X=" + ("true" if "X = false" in lines[line] else "false")])
        yield {
            "id": f"copies-{line}-{recipe}",
            "makefile": f"{lines[line]}.PHONY: y x\nx: f.d\n{recipes[recipe]}{chain('')}",
            "states": states,
            "runs": runs,
        }


def on_the_way(seed=1, n=500):
    """Chains of pattern rules at random, with lines that say what stays and what goes, and
    files there of different ages."""
    r = random.Random(seed)
    for i in range(n):
        text = ".PHONY: all z\nall: " + " ".join(r.sample(["f.d", "g.d", "f.c", "g.c", "h.e"], r.randint(1, 3))) + "\n"
        text += "z:\n\techo z >> log.txt\n"
        note = "\techo 'made $@' >> log.txt\n"
        rules = [f"%.{k}: %.{v}\n\tcp $< $@\n{note}" for k, v in CHAIN.items()]
        if r.random() < 0.5:
            rules[r.randrange(3)] = r.choice((f"f.c: f.b\n\tcp $< $@\n{note}%.c: %.b\n\tcp $< $@\n{note}%.d: %.c\n\tcp $< $@\n{note}%.b: %.a\n\tcp $< $@\n{note}",
                                              f"g.b: g.a\n\tcp $< $@\n{note}", f"f.d: f.c g.b\n\tcat $^ > $@\n{note}"))
        rules.append("h.e: " + " ".join(r.sample(["f.c", "f.b", "g.b", "g.c", "f.d", "g.d", "m.txt"], r.randint(1, 3))) + f"\n\tcat $^ > $@\n{note}")
        r.shuffle(rules)
        text += "".join(rules)
        for _ in range(r.randint(0, 3)):
            kind = r.choice((".INTERMEDIATE", ".INTERMEDIATE", ".SECONDARY", ".PRECIOUS"))
            names = r.sample(["f.b", "f.c", "g.b", "g.c", "f.d"], r.randint(1, 2))
            if kind == ".PRECIOUS" and r.random() < 0.5:
                names = [r.choice(("%.b", "%.c"))]
            if kind == ".SECONDARY" and r.random() < 0.3:
                names = []
            text += f"{kind}: {' '.join(names)}\n"
        states = {}
        for s in range(3):
            files = {"f.a": ("fa\n", r.choice((100, 200, 300, 400))), "g.a": ("ga\n", r.choice((100, 200, 300, 400))), "m.txt": ("m\n", r.choice((100, 200, 400)))}
            for name in ("f.b", "f.c", "f.d", "g.b", "g.c", "g.d", "h.e"):
                if r.random() < 0.4:
                    files[name] = (f"there {name}\n", r.choice((90, 150, 250, 350, 450)))
            states[f"s{s}"] = files
        yield {"id": f"way-{seed}-{i}", "makefile": text, "states": states, "runs": [["all"], [r.choice(("f.d", "g.d", "h.e", "f.c"))]]}


def released():
    """[`on_the_way`], where one of the files is released."""
    for case in on_the_way(4, 400):
        change = lambda text: text.replace("h.e", "h.owl")
        states = {name: {change(path): (change(text), age) for path, (text, age) in files.items()} for name, files in case["states"].items()}
        runs = [[change(goal) for goal in run] for run in case["runs"]]
        yield {**case, "id": "released-" + case["id"], "makefile": "RELEASE_ASSETS = h.owl\n" + change(case["makefile"]), "states": states, "runs": runs}


def side_by_side():
    """[`on_the_way`] with two jobs, without what the recipes note, whose order is any."""
    for case in on_the_way(5, 400):
        text = "".join(line for line in case["makefile"].splitlines(True) if "log.txt" not in line)
        yield {**case, "id": "jobs-" + case["id"], "makefile": text, "runs": [["-j2"] + run for run in case["runs"]]}


def kept_lines():
    """Files that lines under one, two and three switches keep and remove, by name and by the
    files a pattern names (as #1071)."""
    lines = {
        "i": ".INTERMEDIATE: f.y\n", "iw": ".INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard f*.x))\n", "iw2": ".INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard *.x))\n",
        "s": ".SECONDARY: f.y\n", "s0": ".SECONDARY:\n", "p": ".PRECIOUS: f.y\n", "p%": ".PRECIOUS: %.y\n", "n": "extra: f.y\n",
    }
    rules = {
        "patterns": "%.z: %.y\n\tcp $< $@\n%.y: %.x\n\tcp $< $@\n",
        "named": "f.z: f.y\n\tcp $< $@\ng.z: g.y\n\tcp $< $@\n%.y: %.x\n\tcp $< $@\n",
    }
    tree = {"f.x": ("f\n", 300), "g.x": ("g\n", 300)}
    states = {"none": tree, "y": {**tree, "f.y": ("there\n", 200), "g.y": ("there\n", 400)}}
    names = ("IMP", "MIR", "PAT")
    for rule, (one, two) in itertools.product(rules, itertools.product(lines, lines)):
        for defaults in (("true", "true"), ("true", "false"), ("false", "false")):
            text = "".join(f"{s} = {v}\n" for s, v in zip(names, defaults)) + ".PHONY: all\nall: f.z g.z\n" + rules[rule]
            text += inside("IMP", lines[one]) + inside("MIR", lines[two])
            yield {
                "id": f"kept-{rule}-{one}-{two}-{defaults[0]}-{defaults[1]}",
                "makefile": text, "states": states,
                "runs": [["all"], ["IMP=false", "all"], ["MIR=false", "all"], ["IMP=false", "MIR=false", "all"], ["IMP=true", "MIR=true", "all"], ["IMP=true", "all"], ["MIR=true", "all"]],
            }
    for rule, three in itertools.product(rules, itertools.product(("i", "iw", "s", "p"), repeat=3)):
        text = "IMP = true\nMIR = true\nPAT = true\n.PHONY: all\nall: f.z g.z\n" + rules[rule] + "".join(inside(s, lines[k]) for s, k in zip(names, three))
        yield {
            "id": f"kept3-{rule}-{'-'.join(three)}", "makefile": text, "states": {"none": tree},
            "runs": [[f"{s}=false" for s, off in zip(names, offs) if off] + ["all"] for offs in itertools.product((True, False), repeat=3)],
        }


def switches(seed=1, n=500):
    """Own targets under two switches at random: rules, prerequisites, phony lines and `else`
    halves (as #1106)."""
    r = random.Random(seed)
    names = ["p", "q", "a.txt", "b.txt", "c.txt", "d.txt", "src.txt", "gone.txt"]
    for i in range(n):
        x, y = r.choice(("true", "false")), r.choice(("true", "false"))
        one = lambda: r.choice((None, None, None, "X", "!X", "Y", "!Y"))
        text, phony = "", [n for n in ("p", "q")]
        for t in ("p", "q", "a.txt", "b.txt", "c.txt", "d.txt"):
            order = ["p", "q", "a.txt", "b.txt", "c.txt", "d.txt"]
            later = order[order.index(t) + 1:] + ["src.txt"] + (["gone.txt"] if r.random() < 0.1 else [])
            wants = r.sample(later, min(len(later), r.randint(0, 2)))
            bar = " | " if len(wants) == 2 and r.random() < 0.2 else " "
            recipe = "" if r.random() < 0.15 else f"\techo 'made {t}' >> log.txt\n" + ("" if t in phony else f"\techo {t} > $@\n")
            line = f".PHONY: {t}\n" if t in phony and r.random() < 0.8 else ""
            rule = f"{t}: {bar.join(wants)}\n{recipe}"
            where = one()
            other = None
            if where and r.random() < 0.3:
                other = f"{t}: {r.choice(later)}\n" + r.choice(("", f"\techo 'other {t}' >> log.txt\n"))
            text += (inside(where, rule + line, other)) if r.random() < 0.6 else line + inside(where, rule, other)
            if r.random() < 0.2:
                text += inside(one(), f"{t}: {r.choice(later)}\n")
        states = {}
        for s in range(2):
            files = {"src.txt": ("src\n", r.choice((100, 300)))}
            for name in ("a.txt", "b.txt", "c.txt", "d.txt"):
                if r.random() < 0.5:
                    files[name] = (f"there {name}\n", r.choice((90, 150, 250, 350)))
            states[f"s{s}"] = files
        goals = [r.choice(("p", "q", "a.txt", "b.txt")) for _ in range(5)]
        args = [[], ["X=true"], ["X=false"], ["Y=true"], ["X=false", "Y=false"], ["X=true", "Y=false"], ["X=true", "Y=true"], ["-k", "X=false"], ["-B", "Y=false"]]
        yield {"id": f"switches-{seed}-{i}", "makefile": f"X = {x}\nY = {y}\n.PHONY: first\nfirst: p a.txt\n" + text, "states": states,
               "runs": [a + [g] for a, g in zip(r.sample(args, 5), goals)]}


def put_in_place():
    """A target that has no recipe, in one half of a conditional or in both, and that what it
    needs puts in place itself (#1219): of the mirrors, the modules and the own targets."""
    writes = {
        "phony": ".PHONY: write\nwrite:\n\techo 'write' >> log.txt\n\tcp other.ofn {t}\n",
        "file": "write:\n\techo 'write' >> log.txt\n\tcp other.ofn {t}\n\ttouch $@\n",
        "not": ".PHONY: write\nwrite:\n\techo 'write' >> log.txt\n",
    }
    of = {
        "mirror": ("mirror/a.owl", "imports/a_import.owl", ""),
        "module": ("imports/a_import.owl", "t.txt", "mirror/a.owl: up.ofn\n\tcp $< $@\n"),
        "own": ("s.txt", "t.txt", ""),
    }
    halves = {"else": ("MIR", True), "else-of-IMP": ("IMP", True), "alone": ("MIR", False), "always": (None, False)}
    for kind, how, half, value, pattern in itertools.product(of, writes, halves, ("true", "false"), (False, True)):
        target, made, more = of[kind]
        switch, has_else = halves[half]
        if pattern and kind != "mirror":
            continue
        rule = (f"{target.replace('a.owl', '%.owl')}: up.ofn" if pattern else f"{target}: up.ofn") + "\n\techo 'made it' >> log.txt\n\tcp $< $@\n"
        bare = f"{target}: write\n"
        body = inside(switch, rule, bare) if has_else else inside(switch, rule) + bare if switch else bare
        top = (f"{switch} = {value}\n" if switch else "") + "IMPORTS = a\n.PHONY: all\nall: " + made + "\n"
        text = top + writes[how].format(t=target) + body + f"{made}: {target}\n\tcp $< $@\n\techo 'made $@' >> log.txt\n" + (more if kind == "module" else "")
        there = {target: ("old\n", OLD)}
        done = {made: ("old\n", OLD - 100)}
        yield {
            "id": f"put-{kind}-{how}-{half}-{value}-{'pattern' if pattern else 'own'}",
            "makefile": text,
            "states": {"none": dict(UP), "there": {**UP, **there}, "made": {**UP, **done}, "both": {**UP, **there, **done}, "both+write": {**UP, **there, **done, "write": ("", 1000)}},
            "runs": [["all"], [target]] + [[f"{switch}={v}", g] for v in ("true", "false") for g in ("all", target) if switch],
        }


def phony_names():
    """A name that a line calls phony under a value of a switch, by where the line stands, where
    the rule of the name does, what that rule does and what needs the name."""
    by = {
        "own": ("t.txt", "t.txt: n\n\techo 'made t' >> log.txt\n\techo t > $@\n"),
        "order-only": ("t.txt", "t.txt: a.src | n\n\techo 'made t' >> log.txt\n\techo t > $@\n"),
        "pattern": ("t.txt", "%.txt: %.src n\n\techo 'made $@' >> log.txt\n\techo t > $@\n"),
        "module": ("imports/a_import.owl", "imports/a_import.owl: mirror/a.owl n\n\techo 'made module' >> log.txt\n\tcp mirror/a.owl $@\n"
                   "mirror/a.owl: up.ofn\n\tcp $< $@\n"),
        "mirror": ("mirror/a.owl", "mirror/a.owl: up.ofn n\n\techo 'made mirror' >> log.txt\n\tcp up.ofn $@\n"),
    }
    recipes = {"logs": "\techo 'made n' >> log.txt\n", "writes": "\techo 'made n' >> log.txt\n\techo n > $@\n", "bare": ""}
    lines = {"if": ("X", None), "ifn": ("!X", None), "other": ("Y", None), "both": ("X", "Y")}
    rules = {"none": (None, ["bare"]), "out": (None, recipes), "if": ("X", recipes), "ifn": ("!X", recipes), "other": ("Y", recipes)}
    for (line, (one, more)), (rule, (switch, kinds)), where, value in itertools.product(lines.items(), rules.items(), by, ("true", "false")):
        for kind in kinds:
            target, stands = by[where]
            phony = ".PHONY: n\n"
            body = inside(one, phony) + (inside(more, phony) if more else "")
            body += "" if rule == "none" else inside(switch, f"n:\n{recipes[kind]}")
            text = f"X = {value}\nY = true\nIMPORTS = a\n\n.PHONY: all\nall: {target}\n\n{body}{stands}"
            there = {**UP, "a.src": ("a\n", 3000), "t.src": ("t\n", 3000), target: ("old\n", OLD), "mirror/a.owl": ("old\n", OLD)}
            yield {
                "id": f"phony-{line}-{rule}-{kind}-{where}-{value}",
                "makefile": text,
                "states": {"there": there, "there+n": {**there, "n": ("n\n", 2500)}},
                "runs": [[target], ["X=true", target], ["X=false", target], ["Y=false", target], ["X=false", "Y=false", target]],
            }


def of_odk_1_7(cases):
    """The same Makefiles for a build that follows ODK 1.7, whose make is GNU Make 4.4.1."""
    for case in cases:
        yield {**case, "id": case["id"] + "-1.7", "makefile": "ODK_VERSION_MAKEFILE = v1.7\n" + case["makefile"], "make": "4.4.1"}


SETS = {
    "needs": needs, "put-in-place": put_in_place, "fetch-tests": fetch_tests, "mirrors": mirrors, "mirrors2": lambda: mirrors(2), "left-copies": left_copies,
    "on-the-way": on_the_way, "on-the-way2": lambda: on_the_way(2, 1500), "kept-lines": kept_lines, "switches": switches, "switches2": lambda: switches(2, 1000),
    "released": released, "side-by-side": side_by_side, "phony-names": phony_names,
    "left-copies-1.7": lambda: of_odk_1_7(left_copies()), "on-the-way-1.7": lambda: of_odk_1_7(on_the_way(3, 700)),
    "kept-lines-1.7": lambda: of_odk_1_7(kept_lines()),
}


def cases(name):
    return list(SETS[name]())


if __name__ == "__main__":
    for name in SETS:
        them = cases(name)
        print(f"{name}: {len(them)} Makefiles, {sum(2 * len(c['states']) * len(c['runs']) for c in them)} builds")
