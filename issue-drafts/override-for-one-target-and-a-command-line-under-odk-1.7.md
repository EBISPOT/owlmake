Under ODK 1.7, a variable that a target overrides is still in its environment where the command line gives it

## What happens

```make
ODK_VERSION_MAKEFILE = v1.7
NAME = plain
a.txt: override NAME = own
a.txt:
	echo "[$$NAME] [$(NAME)]" > $@
```

`om make a.txt NAME=cli` writes `[cli] [own]`. GNU Make 4.4.1 writes `[] [own]`: the recipe finds no `NAME` in its environment at all. It is the same with `override NAME += own` and where no line gives every target a `NAME`. With `export NAME = plain` the two agree, and so they do in a run whose command line does not give `NAME`.

## What should happen

A build that follows ODK 1.7 has in the environment of a recipe what GNU Make 4.4.1 puts there. GNU Make 4.3 writes `[cli] [own]`, so a build that follows an earlier ODK is right as it is.

## Who is affected

A repository on ODK 1.7 with an `override` for one target of a variable it does not export, in a run whose command line gives that variable, where the recipe reads it from its environment. None is known. The recipe finds another value and nothing is said.

Suggested priority: low

## Compared with

GNU Make 4.4.1 from `obolibrary/odkfull:v1.7`, and GNU Make 4.3, against `om make` from the plan alone. Pull request #1212, which changes what a target exports under ODK 1.7, does the same as dev here. Found with random Makefiles for #465.
