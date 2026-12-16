# Asking for `definitions.owl` also writes the pattern term files and the import seed, which make does not build for that goal

## What happens

`om make ../patterns/definitions.owl` writes, besides the modules and
`definitions.owl`:

- one `.txt` term file beside every data table
  (`../patterns/data/default/<pattern>.txt`),
- `tmp/pattern_owl_seed.txt` and `tmp/all_pattern_terms.txt`,

and it reports on `../patterns/pattern.owl` although that was not asked for.

Measured on obophenotype/bio-attribute-ontology at b1d02b9, after one
`../patterns/definitions.owl` in a fresh checkout:

- om 0.5.0 (dev 0861a20): 17 `.ofn`, 17 `.txt`; `tmp/` holds
  `all_pattern_terms.txt` (2,359,658 bytes) and `pattern_owl_seed.txt`.
- GNU Make 4.3 (obolibrary/odkfull:v1.6): 17 `.ofn`, 0 `.txt`; `tmp/` holds
  `oba-preprocess.owl` and nothing else of these.

## What should happen

A request for `../patterns/definitions.owl` builds what that target needs: the
preprocessed edit file, the modules, the definitions. The term files, the
pattern seed and `tmp/all_pattern_terms.txt` are prerequisites of the import
seed and are built when something that needs them is.

## Who is affected

Anyone comparing a tree built by owlmake with one built by make after the
pattern step (OBA's `dosdp` workflow runs exactly this goal). The files are
ignored by git and each is rebuilt when needed, so no release differs.
