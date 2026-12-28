# A pattern rule's own recipe is not run for a file that an earlier recipe also wrote

Suggested priority: low

Found while fixing #879.

## What happens

Two pattern rules make `%.p` and `%.q`, and the recipe for `%.p` also writes a `.q` file. A target needs both. GNU Make
makes `f.p` and then `f.q`, each by its own recipe, so `f.q` holds what its own recipe writes. owlmake makes `f.p`,
finds `f.q` there and up to date, and does not run the recipe for `f.q`. The target is built from the wrong text, and
nothing is said. It happens with the Makefile in the tree and from `owlmake.yaml` alone, and `om make -n` leaves the
recipe out as well.

It is so only for files that are on the way to another one and that the Makefile does not name. For files with rules of
their own, make does what owlmake does.

## What should happen

Both recipes run, as in GNU Make.

## Who is affected

Repositories where the recipe of one pattern rule writes a file that another pattern rule makes. That is an odd
Makefile, and I know of no repository with it.

## How to reproduce

`f.a` is there:

    w: f.r
    	cp $< $@
    %.r: %.p %.q
    	cat $^ > $@
    %.p: %.a
    	echo p > $*.p
    	echo side > $*.q
    %.q: %.a
    	echo own > $*.q

| run | GNU Make 4.3 writes to `w` | owlmake writes |
|---|---|---|
| `make w` | `p`, `own` | `p`, `side` |
