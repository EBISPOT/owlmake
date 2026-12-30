A target's own value does not reach a file it needs that has a default for the same variable, in a run whose environment gives the variable

## What happens

```make
b.txt: NAME ?= mine
a.txt: NAME = own
a.txt: b.txt
	echo "[$(NAME)]" > $@
b.txt:
	echo "[$(NAME)]" > $@
```

`NAME=env om make a.txt` writes `[env]` to `b.txt` and exits 0. GNU Make writes `[own]`: the environment has a value, so the default of `b.txt` counts for nothing, and `b.txt` then has the value of the target it is made for. In a run whose environment does not give `NAME`, both write `[mine]`.

## What should happen

owlmake refuses `a.txt` by name in such a run, as it does where `b.txt` has no line of its own for the variable: a plan states a target once, whatever it is made for. Or it writes `[own]`.

## Who is affected

A repository with such a pair of lines, in a run whose environment has the variable. None is known. The file has another value and nothing is said.

Suggested priority: low

## Compared with

GNU Make 4.3, and GNU Make 4.4.1 from `obolibrary/odkfull:v1.7`, which agree, against `om make` from the plan alone. Found with random Makefiles for #465.
