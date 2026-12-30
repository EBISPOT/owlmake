Writing OBO loses or changes what the ontology says, as ROBOT does

## What happens

This lists 21 faults of `om convert` to an `.obo` file. ROBOT has every one of them, and owlmake copies them in every run, also when the file emulates nothing. In the examples `X_1`, `X_2` … are classes and `R_1`, `R_2` … relations under `http://purl.obolibrary.org/obo/`.

The first eight and the last change the meaning or refuse a good file:

1. **Two definitions of one class become one.** `X_1 = X_2 and R_1 some X_3` and `X_1 = X_4 and R_2 some X_5` are written as four `intersection_of:` lines. Read back, that is a single definition with all four parts. Two definitions by "or" are run together in the same way.
2. **A definition OBO cannot state gives its parent class to another one.** With `X_1 = X_4 and R_1 some X_3` and `X_1 = X_2 and R_1 some (X_3 or X_5)`, the file has the first definition with `X_2` added to it.
3. **A single inverse relation stops the whole file.** An ontology with `SubClassOf(X_1 ObjectSomeValuesFrom(ObjectInverseOf(R_1) X_2))` is refused.
4. **Of three equal relations one is lost.** `EquivalentObjectProperties(R_1 R_2 R_3)` keeps `R_1` and `R_3`.
5. **Of three disjoint relations one is lost.** `DisjointObjectProperties(R_1 R_2 R_3)` keeps `R_1` and `R_3`.
6. **A domain that is an "or" is lost.** `ObjectPropertyDomain(R_1 ObjectUnionOf(X_1 X_2))` is nowhere in the file. The same statement about the range is kept, in `owl-axioms:`.
7. **With `logical-definition-view-relation: R_1`, other definitions are lost or changed.** `X_1 = X_2 and R_2 some X_3` is left out. `X_1 = R_2 some (X_2 and R_1 some X_3)` reads back with `R_1` in the place of `R_2`. owlmake prints a warning, ROBOT does not.
8. **Two classes become one.** `http://a.org/x#foo` and `http://b.org/y#foo` are both written as the term `foo`, which has the parents of both.

These lose an address or a text:

9. A relation of which only `oboInOwl:shorthand "part_of"` is stated is written `id: part_of`, and its address is gone.
10. `oboInOwl:inSubset <http://other.org/y#slim>` is written `subset: slim` and reads back as the subset `slim` of this ontology. The text `"slim"` reads back as that address as well.
11. `rdfs:seeAlso` in the header or on a statement reads back as another property: `…/obo/x#seeAlso` or `oboInOwl:seeAlso`.
12. In `rdfs:comment "a ! b"` everything from the `!` is lost when the file is read, because it is not escaped.
13. Annotations of data properties, datatypes, ordinary annotation properties, unnamed individuals and addresses that are no entity are dropped, their labels too: `AnnotationAssertion(rdfs:label D_1 "dp")`, where `D_1` is a data property.
14. An annotation whose value is an unnamed individual is dropped.
15. An annotation on an annotation of a statement is dropped.
16. The language of a label, a synonym, a `property_value:` and a header text is dropped: `"one"@en` becomes `"one"`.
17. A label or a synonym that is an address becomes a text.
18. Some values go without a word: `owl:deprecated "false"`, `oboInOwl:date "yesterday"` in the header, and an `oboInOwl:id` that is not the term's own.
19. A class that is only declared is not written: `Declaration(Class(X_2))`.
20. **A conversion that is refused leaves an empty file.** Convert an ontology with two labels on `X_1`: the command fails, and an `.obo` file of 0 bytes is there. Read again, it is an empty ontology, with exit 0, so a later `make` can take it for finished.
21. **"Only" inside an "and" becomes "some".** `SubClassOf(X_2 ObjectIntersectionOf(ObjectSomeValuesFrom(R_1 X_1) ObjectAllValuesFrom(R_1 X_3)))` is written as two plain lines, `relationship: R:1 X:1` and `relationship: R:1 X:3`. The second reads back as `R_1 some X_3`. Outside an "and" the line has `{all_only="true"}` and is right.

## What should happen

What OBO has no line for goes into the `owl-axioms:` line of the header, where owlmake already puts much else, so that reading the file gives the ontology back. A name that would stand for two addresses is written in full. A refused conversion leaves no file.

The rule is that of #1220: by default owlmake gives the correct result, and it writes what the tool writes only for a file that emulates a release whose tool has the fault. Each of these then goes into the one list of #1220.

## Who is affected

Everyone who writes an `.obo` file that is not only for people to read. Points 1, 2, 7, 8 and 21 matter most, because the file then says something the ontology does not. Two definitions on one class are not rare: a comment in the code speaks of eight EFO classes that have them. Points 13 to 19 are seldom noticed.

Suggested priority: medium

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`. All 21 were run in owlmake and in ROBOT, and point 21 also in ROBOT 1.9.8 and 1.9.10 (ODK 1.6 and 1.6.1). Of 157 files with one kind of statement each, 151 came out byte for byte the same; the other 6 differ only in the frames for individuals, which is owlmake's own convention.

#1202 already names two more of the same sort, so they are not repeated here: notes on why a merged term is obsolete, and a shorthand stated of a class.
