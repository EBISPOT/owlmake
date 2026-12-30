# A query that joins numbers written two ways, such as 2.5 and 2.50, answers otherwise than ROBOT around a UNION or an OPTIONAL

Suggested priority: low. It needs an ontology that writes one number two ways, and a query
that joins on it. The second part needs a decision.

Compared with: ROBOT 1.9.11 (`obolibrary/odkfull:v1.7`), `om query` on this branch. dev
(dcf6d6d) gives the same as this branch. ROBOT gives the same answer in two runs.

The ontology for both parts:

```turtle
@prefix : <http://ex/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://ex/o> a owl:Ontology .
:n a owl:AnnotationProperty . :m a owl:AnnotationProperty .
:A a owl:Class ; :n 2.5 .
:B a owl:Class ; :m 2.50 .
:C a owl:Class ; :n 2.500 ; :m 2.5 .
```

## What happens

1. `SELECT * { { ?s :n ?v } UNION { ?s :m ?v } ?t :n ?v }`: the rows are the same, and
   `?v` is written otherwise. ROBOT writes the number as the first part of the query has it
   (`2.50` for `:B`), owlmake as the pattern after the `UNION` has it (`2.5`, `2.500`).
2. `SELECT * { ?s a owl:Class OPTIONAL { ?s :m ?v } ?t :n ?v }`: ROBOT also joins `2.50` with
   `2.5` and `2.500`, and owlmake joins only what is written the same. ROBOT gives 6 rows
   and owlmake 3.

## What should happen

1. The number should be written as the first part of the query has it.
2. To decide. SPARQL joins a term with itself alone, so owlmake's rows are the ones it asks
   for. But owlmake joins numbers by value, as ROBOT does, where no `OPTIONAL` stands before
   the pattern, so the two halves of one query do not go by one rule.

## Who is affected

Whoever joins on numbers or dates that are spelt in more than one way. No query of a
repository is known to.

## What was tried

The joins of the evaluator were told which variables take the term their second side finds.
That mended a `UNION` after the pattern and broke two plain queries that are right today
(`?t :n ?v . :B :m ?v`), because ROBOT also changes the order of the patterns within a block,
and the optimizer does not know that order. A fix has to start from the order that
`src/sparql/order.rs` works out.
