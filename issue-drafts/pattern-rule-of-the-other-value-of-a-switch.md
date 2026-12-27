# A file is made by a pattern rule that the value given to a switch does not have

Suggested priority: medium

## What happens

When a switch is given its other value, owlmake may still make a file with a pattern rule that this value does not have. It may also try the pattern rules in the order they have under the value the plan was written with. The file is then made by the wrong rule, and nothing is said. It happens with the Makefile in the tree and from `owlmake.yaml` alone.

## What should happen

Under each value of a switch, the first pattern rule that value has and that can make the file should make it, as in GNU Make, or the run should be refused by name.

## Who is affected

Repositories that have two or more pattern rules for the same kind of file, where one of them stands inside a conditional or the conditional changes their order. No repository is known to have this yet; it was found with small Makefiles.

## How to reproduce

A rule only one value has. `q.in` exists and `q.no` does not:

```make
X = true
all: q.t
%.t: %.no
	echo "no $*" > $@
ifeq ($(X),true)
%.t: %.in
	echo "in $*" > $@
endif
%.t:
	echo "any $*" > $@
```

`make q.t X=false` (GNU Make 4.3) writes `any q`. `om make q.t X=false` writes `in q`.

Another order. `h.no` exists:

```make
X = true
all: h.t
ifeq ($(X),true)
%.t: %.no
	echo "no $*" > $@
endif
%.t:
	echo "any $*" > $@
ifneq ($(X),true)
%.t: %.no
	echo "no $*" > $@
endif
```

`make h.t X=false` writes `any h`. `om make h.t X=false` writes `no h`.
