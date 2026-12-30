`om kgx transform` calls every Gene Ontology term an "ontology class", where ODK's kgx says process, activity or component

## What happens

`kgx transform` gives each term a category. Where the term has a namespace (`namespace:` in an OBO file), ODK's kgx takes the category from it. `om kgx transform` looks at the prefix of the identifier alone, and has no category for `GO`:

| term | `om kgx transform` | ODK's kgx |
| --- | --- | --- |
| GO:0008150 biological_process | `biolink:OntologyClass` | `biolink:BiologicalProcess` |
| GO:0003674 molecular_function | `biolink:OntologyClass` | `biolink:MolecularActivity` |
| GO:0005575 cellular_component | `biolink:OntologyClass` | `biolink:CellularComponent` |

## What should happen

The category is the one the namespace names, and the one of the prefix where there is no namespace.

## Who is affected

Nobody known today. MONDO is the one repository known to run the command, and none of its 64,110 nodes comes out with another category.

Suggested priority: low

Compared with kgx 2.8.0 in `obolibrary/odkfull:v1.7`, over a file of those three terms.
