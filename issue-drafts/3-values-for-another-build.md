# A recipe that starts a make for another build with a value of its own is refused

Suggested priority: low

## What happens

```make
all:
	$(MAKE) -f sub.mk out.txt X=b
```

with this `sub.mk`:

```make
X = a
ifeq ($(X),b)
out.txt:
	echo is-b > $@
else
out.txt:
	echo is-a > $@
endif
```

`make` writes `is-b`. `om make` stops: "`X=b` asks for a build this plan does not describe: it was resolved with `X=a`, and which rules exist depends on that."

`$(MAKE) -C deep out.txt X=b` is the same, where `deep/Makefile` has `X = a` and `Y := $(X)c`.

## What should happen

The value is written in the configuration, so the plan of the other build can state it as it does one a recipe gives a make of its own build (`recipe_assignments`). A plan is written for each build a recipe starts, but the values the make is given are not handed on when it is.

## Who is affected

A repository whose recipe starts a make in another directory or with `-f`, and gives it a value for a variable that build tests or reads at once. A value only recipes read works. None is known. It is refused by name and writes no wrong file.

## Compared with

GNU Make 4.3. On dev `-f` is refused altogether (issue #880).
