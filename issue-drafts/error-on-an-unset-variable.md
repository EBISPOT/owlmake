# A Makefile that stops when a variable is not set cannot be built even when the variable is set

Suggested priority: medium

Found while fixing #822.

## What happens

A Makefile may refuse to go on when its caller leaves a variable out: `ifndef X`, `$(error X is unset)`, `endif`. owlmake writes its plan as if nobody had set `X`, reaches the `$(error …)` and refuses the Makefile. It does so for the run that does set `X` as well, on the command line or in the environment.

The one-line form `$(if $(X),,$(error X is unset))` is refused the same way.

## What should happen

A run that sets `X` builds. A run that does not is stopped with the message the Makefile gives.

## Who is affected

A repository whose Makefile checks its inputs like this. Such a repository cannot use owlmake at all, whatever its workflows pass. I know of none that owlmake is measured on.

## How to reproduce

```make
ifndef X
$(error X is unset)
endif
out.txt:
	echo $(X) > $@
```

`make out.txt X=1` (GNU Make 4.3) writes `1`. `om make out.txt X=1` fails: "the configuration stops every build itself: X is unset".
