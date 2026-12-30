Under GNU Make 4.3, a target with a default for a variable has that variable empty in its environment where both the command line and the environment give it

## What happens

```make
export
NAME = plain
a.txt: NAME ?= own
a.txt:
	echo "[$$NAME] [$(NAME)]" > $@
```

`NAME=env om make a.txt NAME=cli` writes `[cli] [cli]`. GNU Make 4.3 writes `[] [cli]`. GNU Make 4.4.1 writes `[cli] [cli]`, as owlmake does. Where the command line alone gives `NAME`, all three write `[cli] [cli]`.

## What should happen

A build that follows an ODK before 1.7 does what make 4.3 does. That is a fault make has since fixed, so leaving this as it is and closing the issue is as good an answer.

## Who is affected

A repository on an ODK before 1.7 with `export` on a line of its own and a default for one target, in a run that gives the variable twice. None is known.

Suggested priority: low

## Compared with

GNU Make 4.3, and GNU Make 4.4.1 from `obolibrary/odkfull:v1.7`, against `om make` from the plan alone. Found with random Makefiles for #465.
