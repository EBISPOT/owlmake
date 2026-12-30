Reasoning, relaxing, extracting and renaming lose or invent statements, as ROBOT does

## What happens

This lists 12 faults of `om reason`, `relax`, `extract`, `materialize`, `annotate`, `rename` and `repair`. ROBOT has every one, and owlmake copies them in every run. In the examples `X_1`, `X_2` … are classes and `R_1`, `R_2` … relations under `http://purl.obolibrary.org/obo/`.

1. **`reason` loses that two classes are equal.** From `SubClassOf(X_1 X_2)` and `SubClassOf(X_2 X_1)` it removes both statements, puts each class under `owl:Thing`, and writes nowhere that the two are the same. So with ELK and with HermiT.
2. **`relax` states something that does not follow.** From `X_1 = X_2 and R_1 max 1 X_3` ("at most one") it makes `X_1 SubClassOf R_1 some X_3` ("at least one").
3. **`relax` then `reduce` can lose a parent.** With `X_1 = X_1 and R_1 some X_3` and `SubClassOf(X_1 X_2)`, what is left is `SubClassOf(X_1 X_1)`.
4. **`extract --method MIREOT --branch-from-term` turns relations upside down.** With `R_3` below `R_2` below `R_1` and the term `R_3`, it writes that `R_1` is below `R_2` and `R_2` below `R_3`. For the term `R_1` it brings nothing that is below it.
5. **`extract --method MIREOT --intermediates none` brings the wrong labels.** For `X_1` below `X_2` below `X_3` below `X_4`, branch `X_4`, the module links `X_1` to `X_4` but has the label of `X_2`, which nothing is linked to, and none for `X_1`.
6. **`materialize --create-new-ontology true` throws its result away.** It writes the input as it was.
7. **`reason --annotate-inferred-axioms true` with `--axiom-generators "SubClass ClassAssertion"` is refused.** Only subclass statements can be marked.
8. **`annotate --axiom-annotation` replaces what is there.** A statement with the comment "keep me" has only the new annotation afterwards. Of several new ones only the last stays.
9. **The same option refuses nearly every ontology.** Anything but a subclass statement stops it, even one declared class.
10. **The same option cannot be used as it is meant.** `--axiom-annotation rdfs:comment v` is refused, because it wants three values and then reads them in pairs. It works only when given twice, with the values in odd places.
11. **`rename --prefix-mappings` replaces too much.** With `http://a.org/` to `http://b.org/`, the address `http://a.org/x/http://a.org/y` is changed in both places, not only at its start.
12. **`repair` stops after one step.** If `X_4` is replaced by `X_1`, and `X_1` is itself obsolete, uses of `X_4` are moved to the obsolete `X_1`.

## What should happen

1. The two classes are stated as equal, or the two statements stay.
2. Nothing is said for "at most".
3. A class is never put below itself, and the parent stays.
4. and 5. The hierarchy is written the right way up, with the labels of the classes the module links.
6. The new ontology is what is written.
7. to 10. The annotation is added to every statement it is asked for, beside those that are there, and one annotation can be given with two values.
11. Only the start of an address is replaced.
12. The chain is followed to a term that is not obsolete, or the command says that there is none.

The rule is that of #1220: by default owlmake gives the correct result, and it writes what the tool writes only for a file that emulates a release whose tool has the fault. Each of these then goes into the one list of #1220.

## Who is affected

Points 1 and 2 touch release files, since ODK builds run `reason` and `relax` on every release. A cycle of two classes is usually a mistake of the editors, and this hides it. A comment in the code says that released ontologies already hold statements of point 2. Point 4 reaches modules of relations. The other points are rare, or hit an option that hardly works at all.

Suggested priority: medium

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`. All 12 were run in owlmake and in ROBOT, and gave the same.
