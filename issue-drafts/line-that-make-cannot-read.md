# owlmake skips a Makefile line that GNU Make refuses

Suggested priority: low

## What happens

A line that is no rule, no variable and no directive makes GNU Make stop with "missing separator". owlmake skips the line and builds, and says nothing. A common cause is a recipe line that starts with blanks and not with a tab: the command is lost, and the build passes without it.

## What should happen

owlmake refuses the Makefile and names the line.

## Who is affected

Someone who edits a Makefile and builds only with owlmake. A Makefile that works with `make` is not affected.

## How to reproduce

```make
x:
	echo 1 > $@
this is no line of make
```

`make x` (GNU Make 4.3) fails with `Makefile:3: *** missing separator.  Stop.` `om make x` writes `x` and passes.
