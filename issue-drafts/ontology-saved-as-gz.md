# An ontology saved as `x.owl.gz` goes to `x.owl.gz`, where ROBOT writes `x.owl` unless `--format` is given

## What happens

```
robot convert -i a.obo -o r.owl.gz
```

ROBOT writes the ontology uncompressed to `r.owl`, says nothing and exits with 0. There is no `r.owl.gz`. `robot merge` does the same. With `--format owl` ROBOT does write `r.owl.gz`.

`om convert -i a.obo -o r.owl.gz` writes a compressed `r.owl.gz` in both cases. Unlike `om gzip`, it packs it by the choices of the library owlmake uses, so its bytes are not those of ROBOT's file either (650 and 655 bytes for this ontology).

## What should happen

This is for the owner to choose. Writing the file that was asked for is the better behaviour, and a rule for `r.owl.gz` with this recipe leaves no such file under ROBOT. What could be matched without harm are the compressed bytes where `--format` is given.

## Who is affected

Nobody known. No Makefile found on GitHub saves an ontology this way: they save the ontology and run `gzip -c`, whose bytes `om gzip` now writes.

Suggested priority: low

Compared with ROBOT 1.9.11 (`obolibrary/odkfull:v1.7`) and ROBOT 1.9.10 (`obolibrary/odkfull:v1.6.1`), which do the same. Found while working on issue #1148.
