# After a target the Makefile does not name, owlmake can delete a file make keeps, or keep one it deletes

Suggested priority: low

Found while fixing #879.

## What happens

A run asks for a target that only a pattern rule makes and the Makefile does not name (`om make f.d`). The files made
on the way to it are deleted at the end, except the ones the Makefile names somewhere. owlmake gets two cases wrong,
with the Makefile in the tree and from `owlmake.yaml` alone:

1. `f.g` is on the way and the Makefile names it only under `.SECONDARY`, or only to give it a variable (`f.g: V = x`).
   Make keeps it; owlmake deletes it.
2. One rule makes `f.g` and `f.h`, the Makefile names `f.g`, and the rule is one the plan cannot state for every name
   (it computes something from the name in a way owlmake refuses). Make deletes `f.h`; owlmake leaves it.

## What should happen

The files that are left are the ones GNU Make leaves. For the first case the plan has to say which files the Makefile
names, though no target of the plan needs them.

## Who is affected

Repositories where somebody asks for such a target by hand. The target itself is right in both cases, and a deleted
file is made again when it is next needed. I know of no repository with this.

## How to reproduce

`f.a` is there. Case 1:

    x: f.c
    	cp $< $@
    .SECONDARY: f.g
    %.c: %.a
    	cp $< $@
    %.d: %.g
    	cp $< $@
    %.g: %.a
    	cp $< $@

Case 2:

    ID_f = two
    all: f.g
    %.g %.h: %.a
    	echo g $(ID_$*) > $*.g
    	echo h > $*.h
    %.c: %.g %.h
    	cat $^ > $@

| case | run | GNU Make 4.3 leaves | owlmake leaves |
|---|---|---|---|
| 1 | `make f.d` | `f.d`, `f.g` | `f.d` |
| 2 | `make f.c` | `f.c`, `f.g` | `f.c`, `f.g`, `f.h` |
