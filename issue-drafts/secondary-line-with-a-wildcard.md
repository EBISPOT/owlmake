# Files that a `.SECONDARY` line names through `$(wildcard …)` are deleted

Suggested priority: low

Found while fixing #950.

## What happens

`.SECONDARY: $(patsubst %.a,%.g,$(wildcard *.a))` says that the `.g` file made on the way from each `.a` file stays. When
a run asks for a target the Makefile does not name, owlmake deletes that file at the end, with the Makefile in the tree
and from `owlmake.yaml` alone. A `.SECONDARY` line that writes the names out is right.

## What should happen

The files stay, and the plan states the pattern, so that a file added later is kept too.

## Who is affected

Repositories with such a line where somebody asks for such a target by hand. The file is made again when it is next needed.
I know of no repository with this.

## How to reproduce

    x: f.a
    	cp $< $@
    .SECONDARY: $(patsubst %.a,%.g,$(wildcard *.a))
    %.d: %.g
    	cp $< $@
    %.g: %.a
    	cp $< $@

With a file `f.a`, `make f.d` leaves `f.d` and `f.g` (GNU Make 4.3 and 4.4.1). `om make f.d` leaves only `f.d`.
