# A run that names a variable without the blank an empty reference leaves in it is built with that blank, with no error

Suggested priority: low

## What happens

In `W = a $(EMPTY)`, where `EMPTY` is empty, the value of `W` is `a` and a blank. A run given `W=a` has no
blank there. owlmake takes the two for the same value, accepts the run and builds with the blank. It prints
no error and exits 0.

#498 fixed this for a blank written before a comment (`W = a # note`). It leaves this one as it was.

## What should happen

GNU Make builds with `a` and no blank. owlmake should do the same, or refuse the run by name.

## Who is affected

Probably nobody today: it shows only where a recipe has the value in quotes or a function reads it, and
the run names the variable. I made this up and know of no repository that does it. The ODK's Makefiles have
such values (`ASSETS`), but their recipes read them as lists of words, where the blank does not show.

## How to reproduce

    EMPTY =
    W = a $(EMPTY)
    out.txt:
    	echo "[$(subst a,A,$(W))]" > $@

`make W=a` (GNU Make 4.3) writes `[A]`. `om make W=a` writes `[A ]`.
