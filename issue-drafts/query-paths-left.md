Left in the property paths of `om query` after #1273: four shapes whose rows come in another order than ROBOT's, and a `^` beside a `|` over a number written in two ways

## What happens

`om query` gives a row for each way a property path leads from one term to another, as ROBOT does. Two small things are left where it differs from ROBOT. Both were there before #1273.

**1. The rows are the same and stand in another order.** Over

```
@prefix : <http://x.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://x.org/o> a owl:Ontology .
:p a owl:AnnotationProperty . :q a owl:AnnotationProperty . :n a owl:AnnotationProperty .
:A a owl:Class ; :p :B ; :q :B ; :n "x" , "y" .
:B a owl:Class ; :p :C ; :q :C ; :n "x" .
:C a owl:Class ; :p :C ; :q :A ; :n "y" .
```

| Shape | Query | ROBOT | owlmake |
|---|---|---|---|
| `a/b` whose value is given, where `a` or `b` has a `?`, `*`, `+` or a choice | `SELECT * { ?s (:p)?/:n "x" }` | A, B, A | B, A, A |
| the same after another pattern, where the path starts at a given term | `SELECT * { ?t :n ?w . :A :n/(:p)? ?v }` | all rows of one `?t ?w`, then the next | all rows of one `?v`, then the next |
| `!(a\|^b)` whose value is given | `SELECT * { ?t !(:p\|^:q) :C }` | C, "y", owl:Class, B | B, C, "y", owl:Class |
| a pattern, then a `VALUES`, then a `UNION` | `SELECT * { ?s :q ?t . VALUES ?v { "x" "y" } { ?t :p ?s } UNION { ?u :n ?w } }` | for each pair of `?s ?t` the values of `?v` | for each `?v` the pairs of `?s ?t` |

It is so with and without the emulation of an ODK release. A `LIMIT`, a `REDUCED` or a `GROUP_CONCAT` over such a pattern goes by the order, so it may give another answer.

**2. Some rows are missing in a build that emulates an ODK release, where the ontology has a number written in two ways** and a path has a `^` on one side of a `|`. Over

```
@prefix : <http://x.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://x.org/o> a owl:Ontology .
:n a owl:AnnotationProperty . :k a owl:AnnotationProperty . :p a owl:AnnotationProperty .
:A a owl:Class ; :n 1 ; :p :B .
:B a owl:Class ; :k 01 ; :p :C .
:C a owl:Class ; :k 1 .
```

`SELECT * { ?s ^:n|:p ?t }` has the row `1 :A` in owlmake. ROBOT has that one and `01 :A`: it starts at each number of the ontology and looks it up by its value. `SELECT * { ?s ^:k|^:n ?t }` gives 3 rows, and 6 in ROBOT. `?s ^:k ?t` by itself and `?s :n/^:k ?t` give ROBOT's rows, and so does a path with a `|` and no `^`.

## What should happen

1. The rows stand in ROBOT's order, as they do for the other shapes of a query.
2. In a build that emulates an ODK release, the rows are ROBOT's. That ROBOT joins numbers by their value is in the list of emulated behaviour already ("Numbers and dates written in two ways, in a query"), and this is one place that does not follow it. Without emulation nothing changes: owlmake's rows are right.

## Who is affected

No repository is known to have a query of these shapes whose result is kept as a file.

Suggested priority: low

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`, each query run twice with one result, and `om` with #1273 done, emulating that release and without emulation, with the queries above. Over generated queries, emulating:

- 1,500 queries with a `|` over numbers written in two ways: 1,422 have ROBOT's rows in ROBOT's order, 20 another order, 58 miss rows. With each number written in one way 1,482 are ROBOT's and 18 have another order. All 58 have a `^` in a path with a `|`, or in a `!(a|^b)`.
- 1,500 with a `|` over texts: 1,485 and 13; a `REDUCED` and a `LIMIT` take other rows because of the order.
- 600 paths with no choice of two paths written: 595 and 5.

Related: #1216 has three other shapes of row order, and #1261 has other cases of numbers written in two ways.
