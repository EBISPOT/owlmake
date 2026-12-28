# `ifdef VERSION` makes owlmake refuse every version a run names

Suggested priority: low

Found while fixing #884.

## What happens

Where a Makefile has `ifdef VERSION` and gives `VERSION` a value, a run that names another version is refused, though the conditional holds for that one too. The same goes for `ifdef TODAY`.

If `VERSION = $(TODAY)` and nothing assigns `TODAY`, writing the plan fails, with a message that talks of a command that prints something. There is no such command.

## What should happen

A run may name any version that is not empty, since `ifdef` comes out the same for all of them. The second case builds, or says what is wrong in words that fit.

## Who is affected

A repository that tests `VERSION` or `TODAY` with `ifdef`. I know of none.

## How to reproduce

```make
VERSION = 2026-01-01
ifdef VERSION
V = v$(VERSION)
endif
out.txt:
	echo $(V) > $@
```

`make out.txt VERSION=2027-01-01` (GNU Make 4.3) writes `v2027-01-01`. `om make out.txt VERSION=2027-01-01` fails: "it was resolved with `VERSION=2026-01-01`, and which rules exist depends on that".

With `VERSION = $(TODAY)` as the first line, `make out.txt` builds and `om make out.txt` fails: "uses what a command prints where the plan has no step to run the command: `$(TODAY)`".
