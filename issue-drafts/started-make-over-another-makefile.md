# `$(MAKE) -f other.mk` in a recipe stops the build, where make runs it

Suggested priority: low

## What happens

A recipe may start a make over a second Makefile: `$(MAKE) -f sub.mk part.txt`. owlmake writes the plan and
says nothing about that line. The build then stops when it reaches it:

    Error: `-f sub.mk` names a build of its own, and this repository's plan states one build: name the targets of that one without it.

It is so with the Makefile in the tree and from the plan alone. Only the build's own Makefile may be named
with `-f` (#577).

## What should happen

GNU Make 4.3 and 4.4.1 run the line, so the build should work. That needs the second Makefile's rules in the
plan, since the build may not read a Makefile.

## Who is affected

A repository that keeps part of its build in a second Makefile and starts it with `-f`. I found no such line
in the Makefiles of MONDO, HP and the OMIM ingest, the three I looked at.

## How to reproduce

`Makefile`:

```make
out.txt:
	$(MAKE) -f sub.mk part.txt
	cp part.txt $@
```

`sub.mk`:

```make
part.txt:
	echo part > $@
```

`make out.txt` writes `part.txt` and `out.txt`. `om make out.txt` writes neither and exits 2.

Found while fixing #863.
