# A Makefile that reads `$(MAKEFILE_LIST)` is refused

Suggested priority: low

## What happens

`$(MAKEFILE_LIST)` is make's own list of the Makefiles it has read. People use it to find the folder a Makefile
is in, or to print a help text made from its comments. owlmake refuses the whole build: "`$(MAKEFILE_LIST)`, a
variable make sets itself and the configuration does not: a plan has no value for it".

## What should happen

owlmake now reads included files itself, so it knows the list at each line and could give it. Where a recipe
opens the files in the list, as a help target does, refusing by name is right, because a build from the plan
alone has no Makefile to open.

## Who is affected

None of UBERON, CL and OBA reads it, and neither does the Makefile the ODK generates. The refusal names the cause.

## How to reproduce

    HERE := $(lastword $(MAKEFILE_LIST))
    out.txt:
    	echo "[$(HERE)]" > $@

`make` (GNU Make 4.3) writes `[Makefile]`. `om make` is refused and exits 2.
