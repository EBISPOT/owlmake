JSON, Manchester and Turtle files leave out or spoil part of the ontology, as ROBOT's do

## What happens

This lists 11 faults. ROBOT has every one, and owlmake copies them in every run. In the examples `X_1`, `X_2` … are classes and `R_1`, `R_2` … relations under `http://purl.obolibrary.org/obo/`.

JSON (OBO Graphs):

1. **A definition is written with a part missing.** `X_1 = X_2 and R_1 some (X_3 and X_4)` is written as a definition whose only part is `X_2`. A program that reads it learns that `X_1` and `X_2` are the same.
2. **A parent inside an "and" is lost.** `SubClassOf(X_1 ObjectIntersectionOf(X_2 X_3))` gives no edge, though it says that `X_2` and `X_3` are parents. The OBO file has both.
3. **Many statements vanish and nothing says so.** Of 158 kinds of statement about 60 leave no trace, among them `DisjointClasses(X_1 X_2)`, `EquivalentClasses(X_1 ObjectUnionOf(X_2 X_3))` and "this relation is transitive".
4. **Of two labels one is kept.** `"first"` and `"zweite"@de` give the label `zweite`, without its language. Two definitions go the same way.
5. **An unnamed individual stops the whole file.** An ontology is refused if one of its annotations has an unnamed individual as its value.

Manchester syntax:

6. `EquivalentClasses(R_1 some X_2, R_2 some X_2)` is left out. owlmake prints a warning.
7. `InverseObjectProperties(R_1 ObjectInverseOf(R_2))` is written in a way that neither owlmake nor ROBOT can read back.
8. Annotations of a datatype definition and of a rule are dropped. owlmake prints a warning.
9. An annotation of an address that is no entity is left out.

Turtle and other RDF:

10. An address with a space in it, `<http://z.org/a b>`, is written to Turtle as it is. The file is not Turtle, and neither tool can read it back.
11. With `--strict`, the line `:B a rdfs:Class .` declares nothing. The class is gone, and the command ends well.

## What should happen

- A definition the format cannot hold is left out whole and named in a message, never shortened (1). The parents in point 2 are written as edges.
- What a format has no place for is named in a message, as owlmake already does for some of it in Manchester (3, 5, 6, 8, 9). An untagged or English label is taken before a German one (4).
- No file is written that the same program cannot read: the space is written as `%20` or the file is refused (7, 10).
- With `--strict`, point 11 is reported as a line that could not be read.

The rule is that of #1220: by default owlmake gives the correct result, and it writes what the tool writes only for a file that emulates a release whose tool has the fault. Each of these then goes into the one list of #1220.

## Who is affected

Point 1 reaches everyone who uses the JSON release files for matching or reasoning, since a wrong definition looks like a right one. Points 3 and 4 reach the same people, less harmfully. The Manchester, Turtle and `--strict` points are rare.

Suggested priority: medium

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`. All 11 were run in owlmake and in ROBOT and gave the same files. For point 3 all 158 kinds were run in owlmake and about 30 of those that vanish in ROBOT.
