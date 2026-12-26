# A Makefile's `.DEFAULT_GOAL` line is ignored, so a bare `om make` builds the wrong target

Suggested priority: medium

## What happens

A Makefile can say which target a bare `make` builds: `.DEFAULT_GOAL := second.txt`. owlmake does not read
that line and does not mention it. It builds the first target in the file.

## What should happen

`om make` with no target builds the one the line names, and the plan lists it under `default_targets`.
A line owlmake cannot read should be refused by name.

## Who is affected

I found no ontology repository with such a line: the Makefile the ODK generates has none, and neither do the
Makefiles of UBERON, CL and OBA. It is common in Makefiles in general, so a hand-written build may have one.

## How to reproduce

    .DEFAULT_GOAL := second.txt
    first.txt:
    	echo first > $@
    second.txt:
    	echo second > $@

`make` (GNU Make 4.3) writes `second.txt`. `om make` writes `first.txt` and exits 0.
