# A caller's `NAME=value` for a variable the configuration assigns is refused, where make honours it

A plan is written with every variable the build configuration assigns at the
value it assigns, expanded into the steps that read it. `make NAME=value`
overrides any such variable; a build from the plan cannot, and since #145 says
so by name instead of ignoring the assignment.

## Where it bites

MONDO (73df3748), `src/ontology/Makefile`:

```make
GITHUB_ACTION = false
…
	if [ $(GITHUB_ACTION) = false ]; then $(ROBOT) query -i $@ --use-graphs false …
```

Every QC line of its workflows is `make GITHUB_ACTION=true IMP=false PAT=false …`
(25 lines). `om make GITHUB_ACTION=true IMP=false PAT=false check_version_set`
from the plan alone: "the plan states `GITHUB_ACTION`; it is not a parameter of
this build". Before #145 the same line was accepted from the plan alone and ran
the `false` branch.

EFO (bf8123a8): `make allocate-definitive-ids ROBOT="robot --catalog catalog-v001.xml"`.

## Expected

A variable the configuration assigns and that reaches only command lines a
shell reads, or text a step takes as it stands, can be carried as a parameter
whose default is the assigned value — which is what `NAME ?= value` already
gets. Deciding that for every assigned variable would put a reference in place
of most values in a plan, so the question is which ones: those a recipe tests
in a shell condition, as `GITHUB_ACTION` is, are the measured case.

## Measured on

owlmake `claude/issue-145-caller-variables`, GNU Make 4.3.
