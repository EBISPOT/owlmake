# `om make` does not take `a/b=2` from a command line or the environment as a variable

Suggested priority: low

## What happens

A Makefile variable may have a name such as `a/b`. GNU Make lets a run set it, `make x a/b=2`. owlmake reads the word as a target and stops with "no rule to make target `a/b=2`".

GNU Make also takes such a variable from the environment. owlmake does not see it there and builds with an empty value, without a word. The same goes for `a.b`.

## What should happen

Any word with a `=` in it sets a variable, and one of any name comes from the environment, as in GNU Make.

## Who is affected

A workflow that sets a variable with a character in its name other than a letter, a digit or `_`. From a command line it gets an error, not a wrong file; from the environment, a wrong file. I know of no repository that does this.

## How to reproduce

```make
a/b = 1
x:
	echo "[$(a/b)]" > $@
```

`make x a/b=2` (GNU Make 4.3) writes `[2]`. `om make x a/b=2` fails with "no rule to make target `a/b=2`".

With the first line left out, `env a/b=2 make x` writes `[2]` and `env a/b=2 om make x` writes `[]`.
