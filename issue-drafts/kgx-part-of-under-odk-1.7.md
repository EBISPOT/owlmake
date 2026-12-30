# `om kgx transform` writes "part of" as `biolink:related_to`, where ODK 1.7 writes `biolink:part_of`

## What happens

For a class with `relationship: BFO:0000050 X:0000001`, saved as `r.json`:

```
kgx transform r.json --input-format obojson --output kg --output-format tsv
```

| | predicate of the edge in `kg_edges.tsv` |
|---|---|
| `om kgx transform` | `biolink:related_to` |
| kgx 2.6.0 of ODK 1.6.1 | `biolink:related_to` |
| kgx 2.8.0 of ODK 1.7 | `biolink:part_of` |

owlmake has the older answer whichever release a plan states. The newer kgx looks the relation up in the predicate mapping of the Biolink model, so other relations that the model maps are to be expected to differ in the same way; only "part of" was measured.

## What should happen

A build that follows ODK 1.7 (`standard_build: odk-1.7`, or `emulate_odk_version: 1.7`) writes the predicate kgx 2.8.0 writes, and one that follows ODK 1.6.1 what it writes now. The mapping has to be owlmake's own data, since a build cannot fetch the Biolink model while it runs.

## Who is affected

Repositories that make a knowledge graph with `kgx transform`: MONDO's Makefile does, for its release and its subsets. Issue #1058 says the same of SemSQL and sssom, which also write as ODK 1.6.1 whatever release a plan states.

Suggested priority: medium

Compared with `obolibrary/odkfull:v1.7` (kgx 2.8.0) and `obolibrary/odkfull:v1.6.1` (kgx 2.6.0). Found while testing `om odk-mapping` (issue #205).
