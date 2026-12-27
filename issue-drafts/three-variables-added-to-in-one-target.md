# Naming a variable on the command line is refused when one target reads three variables that lines add to

Suggested priority: low

## What happens

A target reads three or more variables that the Makefile adds to with `+=`, each with no value above that
line or only a default (`?=`). A run that names one of them on its command line stops with "asks for a build
this plan does not describe". The same value in the environment works, for up to five such variables.

## What should happen

GNU Make takes the value from the command line and builds.

The plan states how the target is built for each kind of value each variable may have: from the
environment or the command line, empty or not. With three variables that is 64 ways, and owlmake writes at
most 32. Two of the four kinds, an empty and a non-empty value from the command line, always give the same
steps, so counting them once would allow three variables. Any number would need each variable stated by
itself.

## Who is affected

Makefiles with several option lists built up by `+=` and used in one recipe, in a workflow that sets one on
the command line. Variables read by different targets are not affected.

## How to reproduce

    A ?= a
    A += x
    B ?= b
    B += x
    C ?= c
    C += x
    out.txt:
    	echo "[$(A)] [$(B)] [$(C)]" > $@

`make out.txt A=q` (GNU Make 4.3) writes `[q] [b x] [c x]`. `om make out.txt A=q` is refused.

Found while fixing #774.
