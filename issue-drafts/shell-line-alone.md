# A Makefile line that is only `$(shell …)` is not run

Suggested priority: medium

Found while fixing #822.

## What happens

GNU Make runs a line such as `$(shell mkdir -p tmp)` when it reads the Makefile. owlmake passes over the line and says nothing: the command never runs. If a recipe needs what the command made, that recipe fails later with an error about a missing folder. If nothing needs it, the build passes with less done.

What the command prints matters too. GNU Make reads it as a line of the Makefile, so text that is no rule stops the build. owlmake does not see it.

## What should happen

The plan states the command as one a build runs once, when it starts, as it does for `X := $(shell …)`. If the command prints something, the build fails and says so.

## Who is affected

A repository that makes its folders this way at the top of its Makefile. I know of none that owlmake is measured on.

## How to reproduce

```make
$(shell mkdir -p tmp)
out.txt:
	echo 1 > tmp/x.txt
	cp tmp/x.txt $@
```

`make out.txt` (GNU Make 4.3) writes `out.txt`. `om make out.txt` fails: "write ./tmp/x.txt: No such file or directory".
