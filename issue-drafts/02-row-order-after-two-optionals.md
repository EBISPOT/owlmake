# A query with two OPTIONAL parts and a pattern that uses both gives its rows in another order than ROBOT

Suggested priority: low. The rows are the same; only their order differs, and an `ORDER BY`
settles it.

Compared with: ROBOT 1.9.11 (`obolibrary/odkfull:v1.7`), which gives the same order in two
runs, and `om query` on this branch. dev (dcf6d6d) gives the same as this branch.

## What happens

Over six classes, of which some have no label and some no superclass:

```sparql
SELECT * {
  ?s a owl:Class
  OPTIONAL { ?s rdfs:label ?l }
  OPTIONAL { ?s rdfs:subClassOf ?u }
  ?m :n ?l . ?u ^rdfs:subClassOf ?w
}
```

owlmake gives ROBOT's rows in another order. It is so with `DISTINCT` and without it.

A second query of the kind is `?s a owl:Class OPTIONAL { ?s rdfs:label ?l } { SELECT REDUCED
?l { ?m rdfs:label ?l } }`. There ROBOT also repeats rows another number of times, which
SPARQL leaves open.

## What should happen

The rows should come in ROBOT's order, so that a table a repository commits does not change
when it is built with owlmake.

## Who is affected

A repository whose query has this shape and no `ORDER BY`. No query of a repository is known
to.

## Where it is

`src/sparql/order.rs` plans the lookups of a part for the variables it finds bound. After an
`OPTIONAL` a variable is bound in some solutions only, and the plan holds that choice for one
variable at a time.
