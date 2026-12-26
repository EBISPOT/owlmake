# A file that a Makefile includes (`include extra.mk`) is not read, with no error

Suggested priority: medium

## What happens

owlmake skips every `include` line it finds in a Makefile, and says nothing. A variable that the included
file sets is empty, so a target that uses it is built with nothing in its place and the run exits 0. A
target that the included file makes does not exist, which is an error by name.

It is the same in a repository the ODK set up, where the line stands in the repository's own
`<id>.Makefile`.

## What should happen

GNU Make reads the file where the line stands, so its variables and rules are part of the build. The plan
should hold what the file says, as it does for `<id>.Makefile`. If owlmake cannot read one, it should
refuse by name.

## Who is affected

Any repository that splits its own rules over several files. The generated ODK Makefile includes only
`<id>.Makefile`, which owlmake reads by another route, so a repository with nothing but that is fine. I did
not look for repositories that have such a line.

## How to reproduce

`Makefile`:

    include inc.mk
    out.txt:
    	echo "[$(X)]" > $@

`inc.mk`:

    X = x
    other.txt:
    	echo other > $@

`make out.txt` (GNU Make 4.3) writes `[x]`. `om make out.txt` writes `[]` and exits 0.
`om make other.txt` fails, saying that there is no rule for the target; make builds it.
