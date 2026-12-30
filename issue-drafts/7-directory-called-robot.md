# A recipe that keeps the name of a folder called `robot` in a shell variable fails

Suggested priority: low

## What happens

```make
all:
	r=d/robot; mkdir -p $$r; echo hi > $$r/x.txt; cat $$r/x.txt
```

`make` prints `hi`. `om make` fails the target: "cat: /tmp/owlmake-shims-…/robot/x.txt: Not a directory". The value is taken for the program `robot`, since nothing is at `d/robot` when the line starts, and is replaced by the path of owlmake's command.

A folder that is there before the line runs is left alone.

## What should happen

`d/robot` is the folder the line makes.

## Who is affected

A repository with such a line. None is known. The target fails, and no wrong file is written. It is so on dev too.

## Compared with

GNU Make 4.3 with `/bin/sh`.
