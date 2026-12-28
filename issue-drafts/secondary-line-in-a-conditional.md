# A `.SECONDARY` line inside a switch's conditional counts whatever the switch is

Suggested priority: low

Found while fixing #950.

## What happens

A `.SECONDARY` line says that a file made on the way to another stays. Inside `ifeq ($(IMP),true)` it should count only
when `IMP` is `true`. owlmake writes one list of the files a build deletes, for every value of the switch, so a run with
`IMP=false` keeps the file too. It is so with the Makefile in the tree and from `owlmake.yaml` alone.

## What should happen

A run leaves the files make leaves for the value it gives the switch. The plan has to say for which values of a switch a
file is deleted.

## Who is affected

Repositories with a `.SECONDARY` or `.PRECIOUS` line inside a conditional on a switch. The file that stays is an extra one,
and nothing else is wrong. I know of no repository with this.

## How to reproduce

    IMP = true
    x: f.a
    	cp $< $@
    ifeq ($(IMP),true)
    .SECONDARY: f.g
    endif
    %.d: %.g
    	cp $< $@
    %.g: %.a
    	cp $< $@

With a file `f.a`, `make IMP=false f.d` leaves `f.d` (GNU Make 4.3 and 4.4.1). `om make IMP=false f.d` leaves `f.d` and
`f.g`.
