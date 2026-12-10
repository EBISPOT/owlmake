# A conditional on a parameter records one branch, so the parameter cannot be given

A variable the configuration reads and never assigns is a parameter of the
build. Where a conditional tests it, the plan is written under the unset value
and says so (`parameters: NAME: fixed: the conditional on … tests it`), and a
run that gives the parameter any value is refused by name — including a value
that selects the same branch.

## Reproduce

EFO's Makefile (bf8123a8):

```make
ifdef RELEASE_DATE
RELEASE_DATE_ARG = --date "$(RELEASE_DATE)"
endif
…
	python3 ../scripts/generate_release_notes.py … $(RELEASE_DATE_ARG) …
```

Its CI runs `make release_notes PREVIOUS_VERSION="$PREV" RELEASE_DATE="$DATE"`.
`om make release_notes PREVIOUS_VERSION=3.93.0 RELEASE_DATE=2026-12-01` is
refused: "`RELEASE_DATE=2026-12-01`, from the command line, asks for a build
this plan does not describe: the plan was written with `RELEASE_DATE` unset".
`PREVIOUS_VERSION` alone is taken.

Small tree:

```make
ifeq ($(MODE),fast)
SPEED = fast
else
SPEED = slow
endif
out.txt:
	echo "$(SPEED)" > $@
```

`make out.txt MODE=slow` writes `slow`; `om make out.txt MODE=slow` is refused,
though the plan describes exactly that build. So is `MODE=slow` in the
environment.

## Expected

Both branches recorded as declared parameter space, as the two values of a
rebuild switch are: the plan holds what each branch assigns and which targets
differ, and a run's value selects one. At the least, a value that selects the
recorded branch is taken.

## Measured on

owlmake `claude/issue-145-caller-variables` (based on `dev` c07e991), GNU Make 4.3.
