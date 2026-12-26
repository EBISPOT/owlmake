# A Makefile is refused when several files share one recipe that only starts another make

Suggested priority: medium

## What happens

A rule can say that one recipe makes several files at once (`a.txt b.txt &: …`). If that recipe is only a call of `$(MAKE)`, owlmake refuses the whole Makefile and builds nothing, whichever target was asked for. The message is about owlmake's own file and does not help the reader: "target `b.txt` says it is `made_by` `a.txt`, and this file states no target `a.txt` with steps".

## What should happen

owlmake builds these files as `make` does.

## Who is affected

The OMIM ingest, whose Makefile has two such rules (for the OMIM downloads and for Mondo's mappings). It cannot be built with owlmake until this works.

## How to reproduce

```make
x: a.txt b.txt
	cat a.txt b.txt > $@
a.txt b.txt &:
	$(MAKE) fetch
.PHONY: fetch
fetch:
	echo a > a.txt
	echo b > b.txt
```

`make x` (GNU Make 4.3) writes the three files. `om make x` stops with the message above.
