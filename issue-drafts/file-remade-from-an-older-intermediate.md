# A file is made again on every build when a recipe of the same run leaves an old intermediate file

Suggested priority: low

## What happens

A recipe of the run writes an intermediate file and gives it an old date, older than the file it is made
from. A second target then needs that file. owlmake makes the intermediate file again, and everything after
it, on every build. At the end it deletes the intermediate file. It is so with the Makefile in the tree and
from the plan alone.

## What should happen

GNU Make 4.3 does that on the first build only. On the second it leaves the finished file alone and keeps the
intermediate file. GNU Make 4.4.1 makes the files again each time, as owlmake does, but keeps the
intermediate file. #648 decided to follow the make of the ODK image owlmake stands in for, which is 4.3 for
ODK 1.6.1.

## Who is affected

Somebody who asks for two targets in one run, where the first puts an old copy of an intermediate file in
place, for instance with `cp -p`, `touch -d` or by unpacking an archive. The contents come out the same; the
cost is work done again. No repository is known to do this.

## How to reproduce

```make
.PHONY: x y
x: f.c
y:
	cp f.a f.b
	touch -d '1 hour ago' f.b
%.b: %.a
	cp $< $@
%.c: %.b
	cp $< $@
```

With a file `f.a` ten minutes old in the folder, build `y x` twice. The second build:

| | makes for `x` | files there at the end |
|---|---|---|
| GNU Make 4.3 | nothing | `f.a f.b f.c` |
| GNU Make 4.4.1 | `f.b`, `f.c` | `f.a f.b f.c` |
| owlmake | `f.b`, `f.c` | `f.a f.c` |

## What is known so far

With `y` and `x` as two commands, make 4.3 also makes `f.b` and `f.c` again. So 4.3 leaves them only where
`f.b` appears during the run. A likely reason, not checked in its source, is that it goes by the list of
files it read before `y` ran.

Found while fixing #863.
