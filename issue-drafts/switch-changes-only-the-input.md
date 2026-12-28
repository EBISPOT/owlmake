# A build switch that only changes which file a command opens is ignored

Suggested priority: medium

Found while fixing #955.

## What happens

A Makefile has a rule in each half of a conditional, and the two recipes differ only in the file their command opens (`-i a.ofn` in one, `-i b.ofn` in the other). `om make` builds the target from the first file whatever value the run gives the switch, and says nothing. It does so with the Makefile in the tree and from `owlmake.yaml` alone.

The plan has no trace of the second half: the two halves are compared by what they need and by their steps, and the file a command opens (`input`) is neither. Where the command names its file in its step as well, as `merge` does, or where the prerequisites differ, the halves are told apart and the build is right.

## What should happen

The target is built from the file that the half the run chooses names, as GNU Make does.

## Who is affected

A repository with a rule in both halves of a conditional, where both list the same prerequisites and run the same command on another file. No such repository is known. The result is a wrong ontology and no message.

## How to reproduce

`Makefile`:

```
FAST = true
ifeq ($(FAST),true)
o.ofn: a.ofn b.ofn
	robot convert -i a.ofn -f ofn -o $@
else
o.ofn: a.ofn b.ofn
	robot convert -i b.ofn -f ofn -o $@
endif
```

With any two ontologies as `a.ofn` and `b.ofn`:

```
om make FAST=false o.ofn
```

`o.ofn` holds `a.ofn`. After GNU Make 4.4.1 with ROBOT 1.9.11 it holds `b.ofn`.
