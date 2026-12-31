Fixes #1215
Fixes #1259
Fixes #1216
Part of #1261

Neither `CLAUDE.md` nor the plan schema is changed. "Dev" below is 99c82c13, where the branch began, unless a line says otherwise.

## #1215: MONDO's two queries

Both are answered within 8 GB, by the same bytes as on dev.

@@T1215@@

**What held the memory.** Measured on dev first: since #1209 `rare_subset_analysis.sparql` fits (800,703 solutions), and `construct-indirect-subclass-of.sparql` did not fit in 6.5 GB.

- That query joins each class with every ancestor of its parents: 1,499,279 solutions, from which `CONSTRUCT` makes 7.5 million triples and 465,296,383 bytes of Turtle.
- Finding them held little. What came after did not. Each solution was held as a row of terms, each with its own text, and a list of places on the heap to sort it by. Each triple was then held twice, once in the set that drops repeats and once in the subject's block for the writer, each time with the text of its three nodes.
- `query` now holds each term once, a solution as a row of numbers, its place in one flat list, and a graph as triples of numbers (`src/sparql/solutions.rs`, `order.rs`, `io/jena_ttl.rs`). Every form of answer goes through it: `SELECT`, `CONSTRUCT`, `verify`, `report`, `arq`, `dosdp` and the library.

**Every query of the six repositories.** All 523 query files of MONDO, HPO, UBERON, CL, GO and EFO that are a `SELECT` (469) or a `CONSTRUCT` (54), wherever they stand, each in a process of its own over the released ontology, limited to 6.5 GB and 150 s, three at once. (The 569 of #1210 are those under `sparql/` of nine repositories; OBA, AISM and HAO were not asked again.)

@@TALL@@

@@FIT@@

## #1259, second point: `om report` over many synonyms

The query of `duplicate_exact_synonym` finds the texts that stand on several entities, joins them with every synonym by the property alone, and then filters by `UCASE(?value) = ?syn_std`. In VBO that tried 3,800 texts with each of 31,709 synonyms, 120 million pairs. Such a join now looks its pairs up by the value the filter has equal (`deps/sparopt/src/equal_values.rs`, `JoinAlgorithm::MatchByValue`). It is taken wherever a filter says that an expression of one side equals an expression of the other, in any query.

VBO, that rule alone: 84.4 s to 3.4 s, the same bytes, 14,980 rows. The default profile over 24 released ontologies, median of three runs, the two binaries turn about on an otherwise idle machine:

@@TREP@@

## #1259, first point, and #1216

- **Two axioms that differ only in which strings are typed.** ROBOT keeps both from functional syntax, OWL/XML and Manchester. It loses nothing and says nothing false, so it is a convention, and owlmake follows it in every build. Of 400 generated documents, 246 were read as ROBOT 1.9.11 reads them, and 375 are. All 400 have ROBOT's axioms. In 25 two axioms stand in another order (under "Found, not fixed").
- **An annotation whose node is also an expression.** ROBOT reads it and writes a class `error#Error1` that the document does not have. That is a fault, and owlmake's refusal is right. Nothing was done.
- **`_:a owl:inverseOf _:b`.** ROBOT is right to refuse it: an inverse is of a named property, and owlmake left the statement out and said nothing. It is refused by name. Of 300 generated documents, 130 were read or refused as ROBOT does, and 297 are.
- **Three shapes of row order.** Nothing sorts such rows, so the order is a convention, and owlmake has ROBOT's:

| Queries, ROBOT 1.9.11, each asked of it twice | In ROBOT's order, dev | Head |
|---|---:|---:|
| 150 generated, 50 of each shape of the issue | 104 | 150 |
| 420 more, over three other graphs, written before the change and not looked at while making it | 371 | 420 |
| 300 with a `UNION` or an `OPTIONAL` within the second `OPTIONAL` | 246 | 274 |

The rows themselves are the same as on dev in all of the last 720, and no query lost ROBOT's order. Of the last 26, 18 are ROBOT's fault (under "Found, not fixed").

## #1261

- **Points 1 and 2** are done since #1274: under emulation of ODK 1.7 the examples give ROBOT's rows, and with nothing emulated a pattern finds a number as it is written.
- **Point 3, calls on odd terms.** A string of a type derived from `xsd:string` is a string, and blanks around a number, a boolean or a date are left out, as XML Schema says. 2,528 generated calls:

| Reference | Same answer, dev | Head |
|---|---:|---:|
| ROBOT 1.9.11 (v1.7), under its emulation | 1,394 | 1,856 |
| `arq` 6.2.0 (v1.7) | 2,000 | 2,336 |
| `arq` 4.9.0 (v1.6.1) | 1,796 | 2,328 |

  ROBOT fails the whole query for 533 more. No call that had the tool's answer lost it.
- **Point 4, dot segments.** A relative IRI loses them, as RFC 3986 (5.2.4) says. 613 generated calls of `IRI()`: 389 and 450. The rest are relative to the folder the query runs in, which was another for the two tools.
- **Point 5, Java 11's digits.** A new entry of `src/emulation/list.rs`, `DigitsOfJava11`, a convention of ODK 1.6 and 1.6.1. 799,323 doubles and floats against Java 11.0.30: none differs.
- **Left of point 3:** `om arq` under ODK 1.6 writes `"a"@EN-gb` of a query as `"a"@en-GB`, where Jena 4.9.0 leaves it. The parser of RDF files lowers a tag too, so the two have to change together, and that takes a copy of the `oxttl` crate. And a cast of a value with blanks around it to another type.

## Tests

Each was seen to fail without its change.

- `tests/memory.rs`: a query that makes a large graph holds each node once.
- `tests/sparql.rs`: a filter for equal values gives the pairs that have them, and does not look at every pair.
- `tests/cli.rs`: the typed strings in three formats, the refused inverse, 36 more calls in `query-functions`, with a file of ROBOT 1.9.10's answers, and 11 more queries in `query-optionals`. The fixtures were recorded by the scripts beside them (`gen_typed_in_part_fixture.sh`, `gen_query_functions_fixture.sh`, `gen_query_answers_fixture.sh`).

@@STATE@@

## Found, not fixed

- **A `DISTINCT` subquery in ROBOT drops rows it should not.** Over `:a a owl:Class ; :k "x" ; :n "1" .` the query `SELECT * { ?s a owl:Class { ?s :k ?k } UNION { ?s :k ?k } { SELECT DISTINCT ?n { ?m :n ?n } } }` has two rows by SPARQL and in `om query`. ROBOT 1.9.11 gives one: it drops the repeats of all that is known by then, and not of the subquery's own rows alone. `om query` gives two under emulation as well, and the list has no entry for it. 18 of 300 generated queries.
- **Row order after a `UNION` within an `OPTIONAL` that follows another**, with a further `OPTIONAL` and a pattern after it: `SELECT * { ?s a owl:Class OPTIONAL { ?s rdfs:subClassOf ?u } OPTIONAL { { { ?s :k ?l } UNION { ?s :k ?k } } ?s rdfs:label ?l . ?s :k ?k } OPTIONAL { ?s rdfs:subClassOf ?u . ?u :n ?n } ?x ?p ?k }`. The rows are ROBOT's and their order is not, in 8 of 300 generated queries.
- **The order of two axioms where one types a string and the other does not.** With `Prefix(:=<http://ex.org/>)`, a class `:X_1` and an annotation property `:IAO_1`: `AnnotationAssertion(:IAO_1 :X_1 "one"^^xsd:string)` and `AnnotationAssertion(Annotation(:IAO_1 "A:1") :IAO_1 :X_1 "one")`. `robot convert` to functional syntax writes the one with no annotation first, and `om convert` writes it second. ROBOT compares the two strings as equal, which gives no one order for three such axioms. 25 of 400 generated documents.
- **`:p owl:inverseOf _:b .` with nothing said of `_:b` is left out, and no message says so.** ROBOT writes `ObjectInverseOf(<_:genid…>)`, a property of a made-up name.
- **An inverse that nothing uses is left out:** `_:a owl:inverseOf :p .` ROBOT writes `InverseObjectProperties(:p ObjectInverseOf(:p))`.
- **MONDO's `find-disease-type-with-missing-parent.sparql` over `mondo.owl` has no answer after 150 s**, in 2 GB. ROBOT had none after 90 minutes (#1209).
- **`IRI("a:../c")` stays as it is in `om query`, as in ROBOT**, where RFC 3986 gives `a:c`.

@@SQUASH@@

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01BkVUon4g9eQjovEb3kBHDH
