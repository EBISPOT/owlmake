`sssom parse` runs out of memory on the graph of OBA's whole `phenotype_mappings`

## What happens

The last step of OBA's target `phenotype_mappings` reads an OBO Graphs file and writes a mapping set:

```
sssom parse tmp/oba-rg-all.json -I obographs-json -C merged -m config/oba.sssom.config.yml -F BFO:0000051 -o ../mappings/oba-all-phenotype.sssom.tsv
```

With all of the ontologies the target merges, that file has 1.6 GB. On a machine with 15 GB of memory the system kills owlmake after 28 seconds, and the target fails. All the steps before it work there; the largest of them, `robot merge … reduce`, needs 11 GB.

For the mouse phenotypes alone the file has 189 MB. owlmake then needs 1.4 GB and 7 seconds, and the result is right.

owlmake holds the whole graph in memory with its definitions and synonyms, which the step does not use. It then holds each mapping as a table of its own with the names of its columns, and copies all of them once more to sort them.

## What should happen

The step should read of the graph only what it uses (identifiers, labels, cross-references and links) and hold each mapping once, so that the whole target runs with the memory its other steps need.

## Who is affected

OBA (obophenotype/bio-attribute-ontology), for one target that a person runs by hand; neither its release nor its workflows use it. Today the target stops earlier in any case, because 442 classes of the merged ontologies contradict themselves (441 of MONDO, one of OBA), and ROBOT stops there too. The file above was made without those classes.

Suggested priority: low

Compared with: `sssom` 0.4.16 of the ODK 1.6 image, for the mouse phenotypes only: the same file, 52,105,899 bytes. For the whole graph there is nothing to compare: the ODK's `relation-graph` 2.3.2, two steps earlier, was killed for memory on the same machine.
