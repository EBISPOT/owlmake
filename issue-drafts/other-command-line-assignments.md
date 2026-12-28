# Some rare ways to set a variable on a command line are still read as targets

Suggested priority: low

Found while fixing #836.

## What happens

`om make x a/b=2` sets the variable `a/b`. These are still read as names of targets, and the run stops with "no rule to make target":

- `a:=2`, `a?=2` and `a+=2`, which GNU Make takes as it takes them in a Makefile.
- A name that holds another character, such as `a,b=2` or `a%b=2`, one that opens with a dot (`.a=2`), and one that is a number (`1=2`).

A variable with such a name is not taken from the environment either. There owlmake uses an empty value and says nothing.

## What should happen

Each sets the variable, as in GNU Make, or is refused with a message that says why.

## Who is affected

A workflow that sets a variable in one of these ways. I know of none.

## How to reproduce

```make
out.txt:
	echo "[$(a)]" > $@
```

`make out.txt a:=2` (GNU Make 4.3) writes `[2]`. `om make out.txt a:=2` fails: "no rule to make target `a:=2`".

With `$(a,b)` in the recipe, `env a,b=2 make out.txt` writes `[2]` and `env a,b=2 om make out.txt` writes `[]`.
