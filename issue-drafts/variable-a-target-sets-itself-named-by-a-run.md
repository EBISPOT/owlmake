# A run that names a variable which its only target sets itself is refused while the Makefile is in the tree

Suggested priority: medium

## What happens

A Makefile may give a variable a value and then give one target its own (`x: V = 4`). When a run names that variable, `om make x V=q`, owlmake refuses it with "`V=q` names nothing this build takes from this run: … the build assigns `V` itself, so no step would be given the value". This happens only while the Makefile is in the tree. From the plan alone the same run builds what GNU Make builds.

## What should happen

The run builds, with the Makefile in the tree as without it, and the target gets the value the run names.

## Who is affected

A repository whose workflow names a variable that is read only by a target with a value of its own for it. The line works with `make` and fails with `om make` until the Makefile is deleted.

## How to reproduce

```make
V = 1
x: V = 4
x:
	echo "[$(V)]" > $@
```

`make x V=q` (GNU Make 4.3) writes `[q]`. `om make x V=q` stops with the message above. With a plan written first (`om make --regenerate --plan-only x`) and the Makefile moved away, `om make x V=q` writes `[q]`.
