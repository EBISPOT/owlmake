# With only the plan, a file that two pattern rules could make is not built when a switch changes one of them

Suggested priority: medium

## What happens

A Makefile has two rules for the same kind of file. The first needs something that is not there, so GNU
Make uses the second. If the second rule reads a variable that a switch changes, `om make` builds the file
while the Makefile is in the tree. From `owlmake.yaml` alone it stops with "no rule to make target `q.t`: it
would be made from `q.no`, which is not there and which nothing makes". No switch has to be given.

If the switch changes nothing in the second rule, both builds work.

## What should happen

The build from `owlmake.yaml` alone tries the second rule, as it does without the switch, and writes what
GNU Make writes.

## Who is affected

A repository with more than one pattern rule for one kind of file, where one of them depends on `IMP`, `MIR`
or a switch of its own, once its Makefile is deleted. I have not checked whether a repository we build has
one.

## How to reproduce

    IMP = true
    ifeq ($(IMP),true)
    V = data
    else
    V = more
    endif
    all: q.t
    %.t: %.no
    	echo no > $@
    %.t:
    	echo "$* $(V)" > $@

`make q.t` (GNU Make 4.3) writes `q data`, and so does `om make q.t`. After `om make --regenerate --plan-only`
and with the Makefile moved away, `om make q.t` fails as above.

Found while fixing #830.
