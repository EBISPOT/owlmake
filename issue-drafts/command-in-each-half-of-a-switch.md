# With a switch turned the other way, a variable keeps what the first half's command printed

Suggested priority: medium

## What happens

A Makefile can give one variable the output of a different command in each half of an `ifeq`. owlmake runs the command of the half the plan was written under and uses its output for the other half too. Nothing is said. If the two halves set plain text, the result is right.

## What should happen

A run that turns the switch gets the output of the command in the half it selects, or is refused by name.

## Who is affected

A repository with `:= $(shell …)` or `!=` for the same variable in both halves of a conditional on a switch such as `IMP`, `MIR` or one of its own, when a run turns the switch. None of the 36 OBO Makefiles I looked at has one.

## How to reproduce

`f` holds `data` and `g` holds `more`.

```make
IMP = true
ifeq ($(IMP),true)
V := $(shell cat f)
else
V := $(shell cat g)
endif
x:
	echo "[$(V)]" > $@
```

| Run | GNU Make 4.3 writes | owlmake writes |
| --- | --- | --- |
| `make x` | `[data]` | `[data]` |
| `make x IMP=false` | `[more]` | `[data]` |

It is the same with a switch of the repository's own (`M = 1`, `ifeq ($(M),1)`, `M=2`), and with the Makefile in the tree and from the plan alone. With `V = $(shell …)` in place of `:=` both runs are right.
