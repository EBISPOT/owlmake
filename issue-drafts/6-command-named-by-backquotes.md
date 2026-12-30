# A recipe line whose command is what backquotes print stops the plan from being written

Suggested priority: low

## What happens

```make
all:
	`echo ./say.sh` hello
```

`make` runs `./say.sh hello`. `om make` writes no plan at all: "the build configuration asks for what owlmake does not answer while writing a plan, or cannot state in one: `echo ./say.sh` is no listing owlmake reads itself (it does not start with `ls`)".

So one such line keeps every other target of the repository from being built.

## What should happen

The line is the shell's to run, as `T=$(echo x); ./$T` is. The plan can hold it as it stands.

## Who is affected

A repository with a line that starts with backquotes. None is known. It is so on dev too.

## Compared with

GNU Make 4.3 with `/bin/sh`.
