# A recipe's `$(MAKE) … NAME=value` for a variable the configuration assigns cannot be honoured from a plan

A recipe that starts a build of its own repository with an assignment —
`$(MAKE) prepare_release … CLEANFILES=tmp/merged-uberon-edit.obo` — asks for the
build *under that value*. Where `NAME` is a rebuild switch or a parameter the
plan declares, the build it starts takes the value. Where `NAME` is a variable
the configuration assigns with `=` or `:=`, the plan states the build under the
configuration's own value and no other, so the step is refused by name when it
runs. Before #145 the assignment was accepted and ignored from a plan alone, and
the plan was rewritten under it while the Makefile was still in the tree.

## Reproduce

```make
TSV =
out.txt:
	$(MAKE) check TSV=data.tsv
	echo done > $@
check: $(TSV)
	echo "checked $(TSV)" > checked.txt
```

`make out.txt` (GNU Make 4.3) writes `checked data.tsv`. `om make out.txt`
fails: "`TSV=data.tsv` names nothing this build takes from a run".

## Where it stands in the reference repositories

Plans written by owlmake at the commit below hold three such steps:

| repository (commit) | target's recipe line | variable |
|---|---|---|
| UBERON c2b056ad | `$(MAKE) prepare_release MIR=false IMP=false PAT=false BRI=true CLEANFILES=tmp/merged-uberon-edit.obo` | `CLEANFILES` (assigned in the generated Makefile, read by `clean`) |
| UBERON c2b056ad | `$(MAKE) public_release GHVERSION="v$(TODAY)"` | `GHVERSION` (assigned `v$(VERSION)`) |
| CL 6f1366a4 | `$(MAKE) public_release GHVERSION=…` | `GHVERSION` |

ODK's own `validate-tsv` idiom (`TSV=` assigned empty, `validate-tsv: $(TSV)`,
`$(MAKE) validate-tsv TSV="$^"`) is the same shape with the variable in a
prerequisite list.

## Expected

The set of assignments a configuration makes to builds of itself is finite and
known when the plan is written. Each is declared parameter space, like the two
branches of a rebuild switch: the plan records the targets as they come out
under the assigned value, and the step selects that variant. A value only a
caller could supply stays refused.

## Measured on

owlmake `claude/issue-145-caller-variables` (based on `dev` c07e991), GNU Make 4.3.
