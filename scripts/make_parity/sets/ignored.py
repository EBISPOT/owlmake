"""Recipes of a mirror, of the name that fetches it, of a module and of a target, in which a line fails (#1225, item 2).
Writes ignored.txt. Every one is run as it is, under -i and under -k."""
import itertools
FAIL = {"first": ["false", "{do}"], "last": ["{do}", "false"], "between": ["{do}", "false", "echo more >> {log}"],
        "whole-line": ["{do} && false && echo no >> {log}", "echo more >> {log}"], "missing": ["cp none.txt $@", "{do}"],
        "alone": ["false"], "none": ["{do}", "echo more >> {log}"], "test": ["if [ -f none.txt ]; then echo no >> {log}; else false; fi", "{do}"],
        "ignored": ["-false", "{do}"]}
def recipe(kind, do, log):
    return "".join("\t" + line.format(do=do, log=log) + "\n" for line in FAIL[kind])
SHAPES = ["mirror", "mirror-by-pattern", "name", "name-and-mirror", "module", "module-by-pattern", "target"]
cases = []
for shape, kind in itertools.product(SHAPES, FAIL):
    head = "ONT = x\nIMPORTS = b\nall: out.txt\nout.txt: imports/b_import.owl\n\tcp $< $@\n"
    module = "imports/b_import.owl: mirror/b.owl\n\tcp $< $@\n"
    mirror = "mirror/b.owl: b.ofn\n\tcp $< $@\n"
    if shape == "mirror": mirror = "mirror/b.owl: b.ofn\n" + recipe(kind, "cp $< $@", "log.txt")
    if shape == "mirror-by-pattern": mirror = "mirror/%.owl: %.ofn\n" + recipe(kind, "cp $< $@", "log.txt")
    if shape == "name": mirror = ".PHONY: mirror-b\nmirror-b:\n" + recipe(kind, "cp b.ofn tmp/mirror-b.owl", "log.txt") + "mirror/b.owl: mirror-b\n\tcp tmp/mirror-b.owl $@\n"
    if shape == "name-and-mirror": mirror = ".PHONY: mirror-b\nmirror-b:\n\tcp b.ofn tmp/mirror-b.owl\n\techo fetched >> log.txt\nmirror/b.owl: mirror-b\n" + recipe(kind, "cp tmp/mirror-b.owl $@", "log.txt")
    if shape == "module": module = "imports/b_import.owl: mirror/b.owl\n" + recipe(kind, "cp $< $@", "log.txt")
    if shape == "module-by-pattern": module = "imports/%_import.owl: mirror/%.owl\n" + recipe(kind, "cp $< $@", "log.txt")
    if shape == "target": head = head.replace("\tcp $< $@\n", recipe(kind, "cp $< $@", "log.txt"))
    for old in ("", "--- mirror/b.owl age=900\nold\n--- imports/b_import.owl age=800\nold module\n"):
        name = f"{shape}-{kind}" + ("-old" if old else "")
        files = "--- b.ofn age=300\nb\n--- mirror/.keep age=900\n\n--- imports/.keep age=900\n\n--- tmp/.keep age=900\n\n"
        runs = ["all", "-i all", "-k all", "-i mirror/b.owl", "-i imports/b_import.owl"]
        cases.append(f"=== {name}\n--- Makefile\n{head}{module}{mirror}{files}{old}--- runs\n" + "\n".join(runs) + "\n")
# With ontology commands, whose ontology one line may hand the next.
R = "robot "
ROBOT = {
    "first": [R + "convert -i none.owl -o tmp/none.owl", R + "annotate -i {i} --version-iri http://x/v -o {o}"],
    "last": [R + "annotate -i {i} --version-iri http://x/v -o {o}", R + "convert -i none.owl -o tmp/none.owl"],
    "handed-on": [R + "annotate -i {i} --version-iri http://x/v -o tmp/a.owl", "false", R + "annotate -i tmp/a.owl --annotation rdfs:label b -o {o}"],
    "to-itself": [R + "annotate -i {i} --version-iri http://x/v -o {o}", R + "annotate -i {o} --annotation rdfs:label b -o {o}", "false", "echo more >> log.txt"],
    "on-the-way": [R + "annotate -i {i} --version-iri http://x/v -o {o}.tmp.owl && false", "mv {o}.tmp.owl {o}"],
    "second": [R + "annotate -i {i} --version-iri http://x/v -o tmp/a.owl", R + "remove -i tmp/none.owl --term http://x/A -o tmp/b.owl", "cp tmp/a.owl {o}"],
    "none": [R + "annotate -i {i} --version-iri http://x/v -o {o}"],
}
for shape, kind in itertools.product(["mirror", "name", "module", "target"], ROBOT):
    def lines(i, o): return "".join("\t" + line.format(i=i, o=o) + "\n" for line in ROBOT[kind])
    out, module, mirror = "\tcp $< $@\n", "\tcp $< $@\n", "mirror/b.owl: b.ofn\n\t" + R + "convert -i $< -o $@\n"
    if shape == "mirror": mirror = "mirror/b.owl: b.ofn\n" + lines("$<", "$@")
    if shape == "name": mirror = ".PHONY: mirror-b\nmirror-b:\n" + lines("b.ofn", "tmp/mirror-b.owl") + "mirror/b.owl: mirror-b\n\tcp tmp/mirror-b.owl $@\n"
    if shape == "module": module = lines("$<", "$@")
    if shape == "target": out = lines("$<", "$@")
    make = "ONT = x\nIMPORTS = b\nall: out.owl\nout.owl: imports/b_import.owl\n" + out + "imports/b_import.owl: mirror/b.owl\n" + module + mirror
    files = "--- b.ofn age=300\nOntology(<http://x/b.owl> Declaration(Class(<http://x/A>)) Declaration(Class(<http://x/B>)))\n" + "".join(f"--- {d}/.keep age=900\n\n" for d in ("mirror", "imports", "tmp"))
    cases.append(f"=== robot-{shape}-{kind}\n--- Makefile\n{make}{files}--- runs\nall\n-i all\n-i imports/b_import.owl\n-i mirror/b.owl\n")
open("ignored.txt", "w").write("".join(cases))
