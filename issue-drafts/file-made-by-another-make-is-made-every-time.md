# A file whose recipe only starts another make is made again on every build

Suggested priority: high

## What happens

Some Makefiles make a file by calling `$(MAKE)` on another target and nothing else. owlmake reads that as "this file needs that target". The other target is usually one that always runs, so owlmake runs it on every build, even when the file is already there. If the recipe downloads the file, the copy in the repository is replaced.

## What should happen

A file that is there, and that is not older than what it needs, is left alone. The recipe runs only when `make` would run it.

## Who is affected

Repositories that fetch a missing file this way. The OMIM ingest does it for a committed file, `data/hgnc/hgnc_complete_set.txt`: `make` uses the committed copy, and owlmake tries to download it each time.

## How to reproduce

```make
x: a.txt
	cat a.txt > $@
a.txt:
	$(MAKE) fetch
.PHONY: fetch
fetch:
	echo new > a.txt
```

Put `mine` into `a.txt`, then build `x`. GNU Make 4.3 leaves `a.txt` alone and `x` holds `mine`. owlmake overwrites `a.txt`, and both files hold `new`.
