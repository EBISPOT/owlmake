# A make that is given several files with `-f` is refused

Suggested priority: low

## What happens

```make
all:
	$(MAKE) -f a.mk -f b.mk out.txt
```

with `X = a` in `a.mk` and `out.txt: ; echo $(X) > $@` in `b.mk`.

`make` reads one file after the other and writes `a`. `om make` stops: "`-f a.mk` `-f b.mk` name one build that is read from several files, and a plan file is of a build that is read from one: name a file that includes them".

The second of two files with one name, used from one directory (`-f a/x.mk` and `-f b/x.mk`), is refused too: both plan files would be `x.mk.owlmake.yaml`.

## What should happen

Both are builds make runs. The owner may prefer the limit: a plan file is named after the one file it stands for, and `CLAUDE.md` now says these two are refused by name.

## Who is affected

A repository with such a line. None is known. Nothing wrong is written.

## Compared with

GNU Make 4.3. On dev every `-f` with another file is refused (issue #880).
