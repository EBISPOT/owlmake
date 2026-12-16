# `pattern_clean` removes the pattern modules when patterns are switched off, where make keeps them

## What happens

`om make PAT=false pattern_clean` removes every per-pattern module and term
file (`../patterns/data/default/*.ofn` and `*.txt`) as well as
`../patterns/all_pattern_terms.txt`. So does anything that runs `clean` under
`PAT=false`, which is what `refresh-imports` does: its recipe is
`$(MAKE) IMP=true MIR=true PAT=false IMP_LARGE=true clean all_imports`, and
`clean` starts with `$(MAKE) pattern_clean`.

Measured on obophenotype/bio-attribute-ontology at b1d02b9, after
`../patterns/definitions.owl` had been built once:

- om 0.5.0 (dev 0861a20), `om make PAT=false pattern_clean`: 17 `.ofn` and 17
  `.txt` before, 0 and 0 after.
- GNU Make 4.3 (obolibrary/odklite:v1.6.1), `make -n PAT=false pattern_clean`
  prints `rm -f ../patterns/all_pattern_terms.txt` and nothing else; after a
  real `make refresh-imports` (obolibrary/odkfull:v1.6) the 17 `.ofn` are still
  there.

## What should happen

Under `PAT=false` the recipe removes `../patterns/all_pattern_terms.txt` alone.
In ODK's Makefile the lists it names — `DOSDP_OWL_FILES_<PIPELINE>` and
`DOSDP_TERM_FILES_<PIPELINE>` — are assigned inside `ifeq ($(PAT),true)`, so
with patterns off they are empty. The built-in rules assign them before the
switch is looked at (`odk::builtin::patterns`), and the plan records one recipe
for `pattern_clean` whatever the switch: the rule itself sits outside the
conditional, so no other branch is recorded for it (`attach_branches` looks
only at targets whose rule a switch guards).

## Who is affected

A repository with DOSDP patterns that runs `refresh-imports`, `clean` or
`pattern_clean` with `PAT=false`. The files are intermediates that the next
`../patterns/definitions.owl` writes again, and they are normally ignored by
git, so no release differs; what differs is the tree between the two commands,
and the work the next build of the definitions has to do when nothing else
changed.
