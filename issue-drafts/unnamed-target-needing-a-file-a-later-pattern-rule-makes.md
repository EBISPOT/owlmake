# A target the Makefile does not name is refused when a later pattern rule makes what it needs

Suggested priority: low

Found while fixing #879.

## What happens

Two pattern rules make `%.h`, and what the first needs is not there, so the second makes `f.h`. The Makefile's own
targets build right. But a run that asks for `f.c`, which the Makefile does not name and which also needs `f.h`, fails:
"no rule to make target `f.n`, needed by `f.h`". `f.n` is what the first rule needs. A run that asks for both (`om make
x f.c`) fails for `x` too, which builds when it is asked for by itself.

It happens with the Makefile in the tree and from `owlmake.yaml` alone.

## What should happen

`f.h` is made by the second rule, as in GNU Make, whichever targets the run asks for.

## Who is affected

A repository with several pattern rules for one kind of file, when a run asks for a target that only a pattern rule
makes. The build stops with an error, so nothing wrong is written.

## How to reproduce

`f.a` is there, `f.n` is not:

    x: f.d
    	cp $< $@
    %.h: %.n
    	cp $< $@
    %.h: %.a
    	echo h > $*.h
    %.d: %.h
    	cp $< $@
    %.c: %.h
    	cp $< $@

| run | GNU Make 4.3 | owlmake |
|---|---|---|
| `x` | builds | builds |
| `f.c` | builds | refused, exit 2 |
| `x f.c` | builds | refused, exit 2 |
