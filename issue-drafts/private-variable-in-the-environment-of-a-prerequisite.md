Under GNU Make 4.3, a `private` value of an exported variable reaches what the target needs, and owlmake does not pass it on

## What happens

```make
export NAME = all
out.txt: private NAME = own
out.txt: a.txt
	cat $< > $@
a.txt:
	echo "[$$NAME] [$(NAME)]" > $@
```

`om make out.txt` writes `[all] [all]` to `a.txt` and exits 0. GNU Make 4.3 writes `[own] [all]`: it keeps the `private` value out of `$(NAME)` in the recipe of `a.txt`, and puts it in the environment of that recipe all the same. GNU Make 4.4.1 writes `[all] [all]`, as owlmake does.

Without `private`, owlmake refuses `out.txt` by name and says that `private` gives the value to `out.txt` alone. Under GNU Make 4.3 that is not so for an exported variable.

## What should happen

A build that follows an ODK before 1.7, whose make is 4.3, builds what that make builds, or refuses `out.txt` by name as it does without `private`. A build that follows ODK 1.7 is right as it is.

It is a choice for the owner: what make 4.3 does here is a fault that make has since fixed, and refusing would also refuse every such target that needs something whose recipe starts a program, whether or not the program reads the variable.

## Who is affected

A repository on an ODK before 1.7 whose Makefile exports a variable, gives one target a `private` value of it, and has a recipe for something that target needs that reads the variable from its environment. None is known.

Suggested priority: low

## Compared with

GNU Make 4.3, and GNU Make 4.4.1 from `obolibrary/odkfull:v1.7`, against `om make` from the plan alone. Found with random Makefiles for #465.
