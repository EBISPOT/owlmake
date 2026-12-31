A build that follows ODK 1.5 (1.5.0) gets the output of a later ROBOT in three places

## What happens

ODK 1.5 has ROBOT 1.9.5. ODK 1.5.1 has ROBOT 1.9.6, which writes some files in another way. In a build whose `owlmake.yaml` says `emulate_odk_version: 1.5.0`, owlmake writes as ROBOT 1.9.6 does:

1. **The base file keeps statements that ROBOT 1.9.5 drops.** `remove --base-iri … --axioms external` in ROBOT 1.9.5 also takes away the domain and the range of the ontology's own object and data properties. ROBOT 1.9.6 and owlmake keep them. In `gallont-base.owl` these are 6 range statements and one class declaration (58,912 bytes with the ODK, 59,530 with owlmake).
2. **OBO files have other prefixes.** ROBOT 1.9.5 writes no `idspace:` line for the prefixes the document declares, such as `dcterms`, `foaf` and `skos`, and gives the addresses under them in full. It writes `skos:closeMatch` as `closeMatch`. In `gallont.obo` 344 lines differ.
3. **OBO Graph JSON files have other contents.** ROBOT 1.9.5 writes no `propertyType`, leaves out the nodes that have neither a label nor anything else said of them, and has another order of nodes. `gallont.json` has 551 nodes with the ODK and 666 with owlmake. `gallont-base.json` has 59 and 111.

In point 1 ROBOT 1.9.5 is wrong, since it loses statements. The other two are ways of writing a file.

Issue #1255 has the smaller differences of the same release. Its point 2, the version of the OWL API in the last line of an OWL file, is the only difference in gallont's other OWL files.

## What should happen

A build that says it follows ODK 1.5.0 writes the bytes ROBOT 1.9.5 writes. Point 1 is then an entry in the list of faults (`src/emulation/list.rs`), for ROBOT 1.9.5 alone. Every other build stays as it is.

## Who is affected

The two repositories on ODK 1.5.0, gallont and the Xenopus phenotype ontology (xpo). Their builds and checks pass. Until this is done, the first release built with owlmake differs from the last one in all `.obo` and `.json` files and in the base file. If the owners are content with that, or move to a later ODK, nothing has to be done.

Suggested priority: low

## Compared with

ROBOT 1.9.5 in the image `obolibrary/odkfull:v1.5` and ROBOT 1.9.6 in `obolibrary/odkfull:v1.5.1`, on 31 December, with owlmake at `95d3739c`: a release of gallont, and a small file with one property of each kind for point 1. The African population ontology (afpo), on ODK 1.5.1, has none of these differences.
