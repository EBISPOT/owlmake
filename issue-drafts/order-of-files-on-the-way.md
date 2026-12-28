# Files that are only on the way to a target are made before the others when they are listed first

Suggested priority: low

Found while fixing #949.

## What happens

GNU Make makes what a target needs in two rounds: first the files that have rules of their own or are there already, then
the missing ones that are only on the way (made by a pattern rule and named nowhere, or listed under `.INTERMEDIATE`).
owlmake makes them all in the order the target lists them. So a recipe can run before the one that writes something it
reads without saying so. It is so with the Makefile in the tree and from `owlmake.yaml` alone.

## What should happen

The recipes run in the order make runs them.

## Who is affected

Repositories where a recipe reads a file it does not list, and works with make because of this order. With the right
prerequisites the files come out the same. I know of no repository with this.

## How to reproduce

    x: one two
    	cat $^ > $@
    .INTERMEDIATE: one
    one: f.a
    	cat list.txt > $@
    two: f.a
    	echo made > list.txt; cp $< $@

With a file `f.a`, `make x` makes `two` and then `one`, and succeeds (GNU Make 4.3 and 4.4.1). `om make x` makes `one`
first and stops, because `list.txt` is not there.
