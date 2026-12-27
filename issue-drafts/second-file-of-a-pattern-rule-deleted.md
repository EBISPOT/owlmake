# The second file of a pattern rule that makes two files is deleted at the end, where make keeps it

Suggested priority: low

## What happens

A pattern rule can make two files at once: `%.g %.h: %.a`. Where both are only needed on the way to another
file, owlmake deletes both at the end of the run. The build succeeds. It is so with the Makefile in the tree
and from the plan alone.

## What should happen

GNU Make 4.3 deletes only the one it asked for first and keeps the other. GNU Make 4.4.1 deletes both, as
owlmake does. #648 decided to follow the make of the ODK image owlmake stands in for, which is 4.3 for
ODK 1.6.1. Under an image with 4.4.1 there is nothing to fix.

## Who is affected

A Makefile with a pattern rule of two files that nothing names, where somebody uses the file make leaves
behind. Nothing is lost for good: the next build that needs the file makes it again. No repository is known
to be affected. MONDO has one rule of this shape (`%_nodes.tsv %_edges.tsv`), but its Makefile lists the files
it makes, so they are not intermediate files.

## How to reproduce

```make
x: f.c
	cp $< $@
%.c: %.g %.h
	cat $^ > $@
%.g %.h: %.a
	cp $< $*.g
	cp $< $*.h
```

With a file `f.a` in the folder, the files there after building `x`:

| | |
|---|---|
| GNU Make 4.3 | `f.a f.c f.h x` |
| GNU Make 4.4.1 | `f.a f.c x` |
| owlmake | `f.a f.c x` |

With `%.c: %.h %.g`, make 4.3 keeps `f.g` instead.

Found while fixing #863.
