#!/usr/bin/env python3
"""Writes the plan-time fixtures of this branch. Creates and overwrites files; deletes nothing."""
import os
F = "/home/user/owlmake/tests/fixtures/plan-time"
ONTO = open("/tmp/claude-0/s/884828799779/scratchpad/t/a1/tree/up/ro.ofn").read()
TERM = "http://purl.obolibrary.org/obo/RO_2\n"
IRIS = "owlmake's ontology command writes the mirror and the module: what is recorded is which IRIs and names stand in them.\n"
ONE = "owlmake's ontology command writes x.owl: what is recorded is which IRIs stand in it.\n"


def fixture(name, files, executable=()):
    for path, text in files.items():
        at = os.path.join(F, name, path)
        os.makedirs(os.path.dirname(at), exist_ok=True)
        with open(at, "w") as f:
            f.write(text)
        if path in executable:
            os.chmod(at, 0o755)


fixture("mirror-whose-recipe-runs-a-command", {
    "robot": IRIS,
    "tree/up/ro.ofn": ONTO, "tree/imports/ro_terms.txt": TERM,
    "tree/up/count.txt": "3\n", "tree/up/names.txt": "beta\ngamma\n", "tree/up/state.txt": "before\n",
    "world/up/count.txt": "4\n", "world/up/names.txt": "zeta\nalpha\nbeta\n",
    "plan-holds": "tr '[:lower:]' '[:upper:]'\nwc -l < up/names.txt\n",
    "tree/Makefile": """\
# The recipe of a mirror runs commands whose output its lines take: once for the mirror at
# hand, when the recipe is about to run, and what they print is what the files hold then.
ROBOT = robot
IMPORTS = ro
STARTED := $(shell cat up/count.txt)

out.txt: imports/ro_import.owl
	grep -h 'IRI\\|comment' mirror/ro.owl imports/ro_import.owl | sort -u > $@
	cat mirror/lines.txt >> $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT --copy-ontology-annotations true -o $@

mirror/%-download.owl: up/%.ofn
	mkdir -p mirror && $(ROBOT) convert -i $< -o $@
	echo downloaded > up/state.txt

mirror/%.owl: mirror/%-download.owl
	$(ROBOT) annotate -i $< --ontology-iri http://x.org/$(shell echo $* | tr '[:lower:]' '[:upper:]') --version-iri http://x.org/$(shell sort up/names.txt | head -1)/$(STARTED) --annotation rdfs:comment "$(shell cat up/state.txt up/names.txt)" -o $@
	echo "$(shell wc -l < up/names.txt | tr -d ' ') names of $*" > mirror/lines.txt
""",
})

READS = {
    "robot": IRIS,
    "tree/up/ro.ofn": ONTO, "tree/imports/ro_terms.txt": TERM,
    "tree/Makefile": """\
# A variable the recipe of a mirror reads is a run's to name, as it is in any other recipe:
# where it is part of an address, where its default is made of another one, and where a
# conditional tests it, so that the mirror has another recipe.
ROBOT = robot
IMPORTS = ro
DAY ?= monday
KEEPER ?= $(DAY)-keeper
MODE ?= slow
SITE = http://x.org

out.txt: imports/ro_import.owl
	grep -h 'IRI' mirror/ro.owl imports/ro_import.owl | sort -u > $@
	cat mirror/log.txt >> $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	$(ROBOT) extract -i $< -T imports/$*_terms.txt --method BOT -o $@

mirror/%-download.owl: up/%.ofn
	mkdir -p mirror && $(ROBOT) convert -i $< -o $@

ifeq ($(MODE),fast)
mirror/%.owl: mirror/%-download.owl
	cp $< $@
	echo "fast, kept by $(KEEPER)" > mirror/log.txt
else
mirror/%.owl: mirror/%-download.owl
	$(ROBOT) annotate -i $< --version-iri http://x.org/$(DAY) --ontology-iri http://x.org/a-$(MODE) -o $@
	echo "$(DAY), kept by $(KEEPER), from $(SITE)" > mirror/log.txt
endif
""",
}
fixture("variable-a-mirrors-recipe-reads", {**READS, "build-args": "DAY=friday\nenv KEEPER=me\nSITE=http://y.org\n"})
fixture("variable-that-gives-a-mirror-another-recipe", {**READS, "build-args": "MODE=fast\nenv DAY=sunday\n"})

STAMP = """\
#!/bin/sh
# Counts the lines it is given, and has a shell run each with the count in its environment.
echo line >> lines.txt
shift
STAMPED=$(wc -l < lines.txt | tr -d ' ')
export STAMPED
sh -c "$*"
"""
SCRIPT = """\
SHELL = ./stamp.sh
ROBOT = robot
N := $(shell cat up/note.txt)
WHO ?= nobody

out.txt: x.owl y.txt
	echo "made for $(WHO) by $(N)" > $@
	@cat y.txt >> $@; echo "it's line $$STAMPED" >> $@
	grep -h IRI x.owl | sort >> $@
	-cat missing >> $@
	cat lines.txt | wc -l | tr -d ' ' >> $@

x.owl: up/ro.ofn
	$(ROBOT) annotate -i $< --ontology-iri http://x.org/$(shell cat up/note.txt | tr a-z A-Z) -o $@
	cp $@ z.owl

y.txt:
	if [ -f up/note.txt ]; then echo yes > $@; else echo no > $@; fi
	mkdir -p made && touch made/t.txt && mv made/t.txt made/u.txt
	@echo "saying so" && true
"""
OF_A_SCRIPT = {
    "robot": ONE,
    "tree/up/ro.ofn": ONTO, "tree/up/note.txt": "one\n", "world/up/note.txt": "two\n",
    "tree/stamp.sh": STAMP, "build-args": "WHO=me\n",
}
fixture("shell-that-is-a-script-of-the-repositorys", {
    **OF_A_SCRIPT, "plan-holds": "./stamp.sh\n",
    "tree/Makefile": """\
# The shell of the recipes is a script of the repository's. What it does with a line is its own
# to say, so it is given every one: an ontology command, a copy, a test and a line that prints,
# and the commands whose output a line takes.
""" + SCRIPT,
}, ["tree/stamp.sh"])
fixture("shell-that-runs-a-script-of-the-repositorys", {
    **OF_A_SCRIPT, "plan-holds": "./stamp.sh\n",
    "tree/Makefile": """\
# The shell of the recipes is one that runs a script of the repository's, which is named by its
# path from the root: the plan names it from the directory the build runs in.
""" + SCRIPT.replace("SHELL = ./stamp.sh", "SHELL = bash $(CURDIR)/stamp.sh"),
}, ["tree/stamp.sh"])
fixture("shell-that-one-value-of-a-switch-makes-a-script", {
    "tree/a.txt": "a\n", "tree/stamp.sh": STAMP,
    "refused-args": "TIMED=yes :: ./stamp.sh\nSHELL=./stamp.sh :: ./stamp.sh\n",
    "tree/Makefile": """\
# One value of a switch, and a run that names one, have the recipes run in a script of the
# repository's. A plan states each recipe one way, by steps owlmake carries out itself here, so
# neither run can be given what the script makes of them.
TIMED = no
ifeq ($(TIMED),yes)
SHELL = ./stamp.sh
endif

out.txt: a.txt
	cp $< $@
	echo again >> $@
""",
}, ["tree/stamp.sh"])
fixture("release-date-of-a-build-whose-shell-is-a-script", {
    "robot": ONE, "tree/up/ro.ofn": ONTO, "targets": "products\n",
    "tree/stamp.sh": '#!/bin/bash\nshift\ntime sh -c "$*"\n',
    "build-args": "ROBOT_ENV=ROBOT_JAVA_ARGS=-Xmx2G\nRELEASEDATE=2020-02-02\nRELEASE_SUFFIX=SNAPSHOT\n",
    "tree/Makefile": """\
# What the Gene Ontology's release workflow gives its make: the date of the release, whose
# default is a command between backticks, and the variables ahead of a command. Each line is the
# script's to run, so each has what the run gives.
all: products

SHELL=./stamp.sh
BASE = http://x.org
ROBOT_ENV = ROBOT_JAVA_ARGS=-Xmx1G
ROBOT = $(ROBOT_ENV) robot
RELEASEDATE ?= `date +%Y-%m-%d`
RELEASE_SUFFIX=
RELEASE_URIBASE = $(BASE)/releases/$(RELEASEDATE)$(RELEASE_SUFFIX)
FILES = x.owl n.txt

ifneq ($(filter products,$(MAKECMDGOALS)),)
ifeq ($(origin RELEASEDATE),file)
$(error products needs an explicit RELEASEDATE=YYYY-MM-DD)
endif
endif

.PHONY: products
products: $(FILES)
	mkdir -p out && cp $(FILES) out
	for f in $(FILES); do gzip -c -n $$f | gzip -dc > out/$$(basename $$f).copy || exit 1; done
	grep -h 'IRI\\|versionInfo' x.owl | sort > out.txt

x.owl: up/ro.ofn
	$(ROBOT) annotate -i $< -V $(RELEASE_URIBASE)/$@ --annotation owl:versionInfo $(RELEASEDATE) -o $@

n.txt:
	$(ROBOT_ENV) sh -c 'echo "$$ROBOT_JAVA_ARGS for $(RELEASEDATE)$(RELEASE_SUFFIX)"' > $@
""",
}, ["tree/stamp.sh"])
