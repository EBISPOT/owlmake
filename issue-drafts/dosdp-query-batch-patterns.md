# `dosdp-tools query --batch-patterns` with a directory as `--template` fails: "Is a directory"

MONDO's `matches` target runs dosdp-tools in batch mode: a list of pattern
names and the directory that holds their files.

```make
matches: tmp/mondo-edit-merged.owl
	$(DOSDPT) query --ontology=$< --catalog=catalog-v001.xml --reasoner=elk --obo-prefixes=true --batch-patterns="$(ALL_PATTERNS)" --template="../patterns/dosdp-patterns" --outfile="../patterns/data/matches/"
```

owlmake plans the line as a shell step running its own `dosdp-tools`, and the
step fails:

```
$ om make matches            # MONDO 73df374, src/ontology
make: running target `tmp/mondo-edit-merged.owl`
make: running target `matches`
dosdp: reading template ../patterns/dosdp-patterns: Is a directory (os error 21)
make: [FAIL] matches: running target `matches`: building matches: step: dosdp-tools query --ontology=tmp/mondo-edit-merged.owl … --batch-patterns="acquired acute …" --template="../patterns/dosdp-patterns" --outfile="../patterns/data/matches/"
Error: 1 target(s) failed: matches
```

Exit 1 after 291 s with the build files present, and exit 1 after 142 s from
`owlmake.yaml` alone (the merged ontology was already built). Nothing is
written under `src/patterns/data/matches/` in either run. `matches_annotations`
has the same shape and was not run.

## Expected

What dosdp-tools does: for each name in `--batch-patterns`, read
`<template>/<name>.yaml` and write `<outfile>/<name>.tsv`.

## Measured on

owlmake debug build of the tree of 96ac33c on `claude/issue-148-listing-record`
(dev 3760d97 + the placed #149 and #147 follow-up). The failing code is
owlmake's `dosdp-tools query`, not anything those commits touch; an earlier
build was not tried.
