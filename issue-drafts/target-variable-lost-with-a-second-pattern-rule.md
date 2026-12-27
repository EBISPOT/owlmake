# A target's own variable is empty when the second of two pattern rules makes the target

Suggested priority: medium

## What happens

When a line gives one target a value for a variable (`q.t: OWN = mine`) and the target is made by a pattern rule that is not the first for its name, the recipe is run without that value. The file is written with the value missing, and nothing is said. It happens with the Makefile in the tree and from `owlmake.yaml` alone. No switch is needed.

## What should happen

The recipe should be given the target's own value whichever pattern rule makes it, as in GNU Make.

## Who is affected

Repositories that give a target a variable of its own and have several pattern rules that fit its name. No repository is known to have this yet; it was found with small Makefiles.

## How to reproduce

`q.no` does not exist:

```make
all: q.t
q.t: OWN = mine
%.t: %.no
	echo "no $*" > $@
%.t:
	echo "$* $(OWN)" > $@
```

`make q.t` (GNU Make 4.3) writes `q mine`. `om make q.t` writes `q `. With the second pattern rule alone, owlmake writes `q mine` too.
