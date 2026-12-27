# An intermediate file is deleted although this run did not make it

Suggested priority: low

Found while fixing #815.

## What happens

At the end of a run, owlmake deletes the intermediate files the run made on the way to something else. It also deletes one that the run only looked at and found up to date, if the file was not there when the run started. A `$(MAKE)` line earlier in the same run may have made that file on purpose.

## What should happen

The file stays when nothing that needs it was made again, as with `make`.

## Who is affected

Anyone who asks for two targets in one run, where the first makes an intermediate file through `$(MAKE)` and the second needs the same file and is already up to date. Nothing is lost for good: the next build that needs the file makes it again. I have not seen it in a real repository.

## How to reproduce

```make
.PHONY: x y
x: f.c
y:
	$(MAKE) f.b f.c
%.b: %.a
	cp $< $@
%.c: %.b
	cp $< $@
```

With a file `f.a` in the folder, `make y x` (GNU Make 4.3) leaves `f.a`, `f.b` and `f.c`. `om make y x` leaves `f.a` and `f.c`.

With `.INTERMEDIATE: f.b` added and `y` making only `f.b`, `make y x` keeps `f.b` as well and owlmake deletes it.
