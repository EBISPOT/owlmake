Mapping sets, translation tables, graphs and OWLTools lose statements, and a "not" becomes a "yes"

## What happens

This lists 17 faults that owlmake copies in every run from sssom, babelon, kgx, three ROBOT plugins, OWLTools and its release runner. In the examples `X_1`, `X_2` … are classes and `R_1`, `R_2` … relations under `http://purl.obolibrary.org/obo/`.

Mapping sets (sssom):

1. **A mapping that says "not" is written as true.** A row `X:3  rdfs:subClassOf  Not  Y:4` becomes the statement "`X:3` is a subclass of `Y:4`" in `sssom convert --output-format owl`. The "not" stands only in a note beside it.
2. **In two JSON formats the "not" is gone.** `--output-format ontoportal_json` and `fhir_json` write the same row as an ordinary mapping.
3. **`sssom dedupe` takes "is" and "is not" for the same mapping** and drops the one with the lower confidence.
4. **Some words are read as nothing.** A label `None`, `NA`, `N/A`, `null` or `nan` comes out as an empty cell.
5. **`sssom merge` drops the licence,** also where both sets have the same one. The result says "unspecified".
6. **`sssom parse` of a JSON graph drops mappings** to an address no prefix covers. sssom says so, and owlmake says nothing.

Translation tables (babelon):

7. **The same words are lost as translations.** A row whose translation is `None` or `nan` has an empty translation after `babelon merge`.

Graphs (kgx):

8. **Of two relations between the same terms one is lost.** `X_1` with `R_1 some X_2` and `R_2 some X_2` gives one edge, where both relations are written as the general `related_to`.
9. **Quotes are cut out.** A text that holds `\"hi\"` comes out as `hi`.

ROBOT plugins:

10. **`uberon:merge-species` drops annotations.** A statement moved from "human limb" to "limb" loses its source and its comments.
11. **`uberon:merge-equivalent-sets` removes every `oboInOwl:id`,** also from classes that are not merged.
12. **`upheno:extract-upheno-relations` uses one part of two.** Where a phenotype is equal to two "has part" expressions, only the first gives a relation.
13. **`kgcl:apply` does not know a term that only an import has.** Where `X_3` is in the ontology and `Y_1` only in what it imports, `create edge X:3 rdfs:subClassOf <…/Y_1>` logs "Class … not found in signature", changes nothing and ends well. Once any statement of the ontology itself names `Y_1`, the same line works in owlmake.

OWLTools:

14. **`--obsolete-replace X:1 X:2` loses the comment and the definition of `X:1`.** It also puts `X:2` below itself if `X:1` was below it, and writes the replacement as a text instead of an address.
15. **Annotations on "same" and "different" are lost in RDF.** An annotated `SameIndividual` or `DifferentIndividuals` of three individuals loses its annotation. For the first the file also holds lines no reader understands.
16. **An annotation on an annotation of the ontology is lost in RDF.**
17. **The release runner's `simple` file loses parents.** With `X_2` below `Y_1` below `X_4`, where `Y_1` belongs to another ontology, `X_2` has no parent at all in the `simple` file. The subsets of the same command do close such gaps.

## What should happen

- A mapping with "not" is never stated as true: it is left out of the OWL statements and keeps its mark, or the format is refused for it (1, 2). "Is" and "is not" stay two mappings (3).
- A cell is a text. Only an empty cell is empty (4, 7).
- A licence that all sets share is kept (5), and what is dropped is named (6).
- Each relation has its edge, and texts stay as they are (8, 9).
- Annotations, identifiers and definitions go along or stay (10, 11, 14 to 16), and both parts count (12).
- A term of an import can be named in a change (13). The `simple` file states `X_2` below `X_4` (17).

The rule is that of #1220: by default owlmake gives the correct result, and it writes what the tool writes only for a file that emulates a release whose tool has the fault. Each of these then goes into the one list of #1220.

## Who is affected

Point 1 matters most: a set that says that two terms do NOT match then says in OWL that they do. Points 4 and 7 lose a label or a translation that happens to be such a word. Point 11 reaches the composite ontologies of UBERON, point 12 those of uPheno, point 17 the ontologies released with the release runner.

Suggested priority: medium

## Compared with

The tools of `obolibrary/odkfull:v1.7`: sssom 0.4.22, babelon, kgx, OWLTools and its release runner. The UBERON plugin is not in that image, so version 0.5.1 was run in its ROBOT 1.9.11. 16 of the 17 were run in owlmake and in the tool, and gave the same. Point 12 was run in owlmake only; that the tool does so is what a comment in the code says.
