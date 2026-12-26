# owlmake ignores the day a Makefile sets itself with `TODAY = …`

Suggested priority: medium

## What happens

owlmake treats `TODAY` as the day of the build. If the repository's Makefile gives `TODAY` a value of its own, as text or from a command, owlmake drops that value without a word and uses the day of the build.

## What should happen

`TODAY` has the value the Makefile gives it, as `VERSION` does already, and `TODAY=` on the command line still replaces it. If a plan cannot say that, owlmake refuses the Makefile and names the line.

## Who is affected

A repository that fixes its release day in the Makefile, or reads it from a file. Its files are written under the wrong day. The usual ODK line, `TODAY ?= $(shell date +%Y-%m-%d)`, is read correctly.

## How to reproduce

```make
TODAY = 2020-01-01
FOLDER = releases/$(TODAY)
x:
	echo "$(FOLDER)" > $@
```

GNU Make 4.3 writes `releases/2020-01-01`. `om make x` writes `releases/` and the day of the build. With `TODAY := $(shell cat day.txt)` or `TODAY != cat day.txt` it is the same: the file is not read. The result is the same with the Makefile in the tree and from the plan alone.
