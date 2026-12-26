# `V ?= a` followed by `V += b` ignores a value of `V` from the environment, with no error

Suggested priority: medium

## What happens

A Makefile that gives a variable a default and then adds to it takes no notice of the caller's
environment. With `V=q` in the environment, owlmake builds with `a b`, the default and the added text, as
if nothing had been given. It prints no error and exits 0.

The plan states `V` as a variable that only a command line gives a value (`command_line_only`), though
the first line is a default.

## What should happen

GNU Make takes the value of the environment in place of the default and adds to it: `q b`. The plan should
say that the environment replaces the default, and the text that is added should stay.

`make V=q` on the command line is right today: it gives `q` in both.

## Who is affected

Any Makefile with a default that a later line, or an included file, adds to, in a workflow that gives the
variable through `env:`. #668 fixed the case next to this one, `V += b` with no line before it.

## How to reproduce

    V ?= a
    V += b
    out.txt:
    	echo "[$(V)]" > $@

`V=q make` (GNU Make 4.3) writes `[q b]`. `V=q om make` writes `[a b]`.
