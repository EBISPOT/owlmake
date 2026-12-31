Three small places left with the `idspace:` lines of OBO files: header names ROBOT misreads, ids ROBOT escapes, and a description that is lost

An OBO file can say what a prefix stands for, with a line such as `idspace: dc http://purl.org/dc/elements/1.1/`. A term or a property under that address then has a short name, `dc:contributor`. Since #1270 owlmake chooses such prefixes itself where a file needs them, and does so safely. The first two points below are about prefixes the ontology brings with it, which owlmake writes as it always has.

## What happens

1. **ROBOT misreads short names in the header of a file with more than twelve kinds of header lines.** ROBOT goes through the header kind by kind, in an order that depends on how many kinds there are. With up to twelve it comes to `idspace:` first, and all is well. With thirteen or more it comes to `property_value:`, `subsetdef:` and `synonymtypedef:` before it knows any prefix. It then reads `property_value: dc:contributor "Ann" xsd:string` as the property `http://purl.obolibrary.org/obo/dc_contributor`, which nobody has. Two of 49 files that were measured have this: UBERON's `uberon-base.owl` (129 statements of the header) and `subsets/aves-basic.owl` (154). owlmake reads both files correctly.

2. **ROBOT escapes some characters of a short id.** If the ontology declares `P` for `http://e.org/P_`, the class `http://e.org/P_1(b)` is written `P:1(b)`. ROBOT reads that as `http://e.org/P_1%28b%29`, which is another class. It does so with every character but letters, digits and `. - * _`. None of the 49 files has such an id.

3. **The description of a prefix is lost.** `idspace: EFO http://www.ebi.ac.uk/efo/EFO_ "Experimental Factor Ontology"` is read and written again without the text in quotes. ROBOT does the same.

## What should happen

1 and 2: without emulation, such an address is written whole, as owlmake does already for the prefixes it chooses itself. The rules are in `src/io/obo/namespaces.rs` (`KINDS_READ_IN_ORDER` for the first, `Parts::with` for the second).

3: the text stays.

A build that emulates an ODK release keeps ROBOT's bytes in all three.

## Who is affected

1: someone who opens such a file of UBERON in ROBOT and asks who made the ontology. The terms are right.

2 and 3: nobody known.

Suggested priority: low

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`. For the first point it read the files owlmake made of obophenotype/uberon edc9de0; the order comes from `getTags` of `org.obolibrary.oboformat.model.Frame`, which returns a Java `HashSet`.
