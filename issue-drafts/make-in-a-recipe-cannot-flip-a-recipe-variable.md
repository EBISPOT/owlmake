# `$(MAKE) sub.txt F=b` in a recipe is refused where `F` only decides the value of a variable that recipes read

Suggested priority: low

## What happens

A recipe starts a second make and gives it another value for `F`. In the Makefile, `F` decides the value of a
variable `X` that only recipes read. The second make is refused: "`F=b` asks for a build this plan does not
describe: it was resolved with `F=a`, and which rules exist depends on that." So the first target fails. The line
after it says "The switches this plan can vary are: (none)", which does not help to find the cause.

## What should happen

The plan states the build under `F=b` as well, as it does for other values a recipe gives, and the second make
builds it.

## Who is affected

I know of no repository with this shape. The build stops with an error, so nothing wrong is written.

## How to reproduce

    F = a
    ifeq ($(F),b)
    X = two
    else
    X = one
    endif
    out.txt:
    	$(MAKE) sub.txt F=b
    	cat sub.txt > $@
    sub.txt:
    	echo $(X) > $@

`make` (GNU Make 4.3) writes `two` to `out.txt`. `om make` fails with the message above and exits 2.
