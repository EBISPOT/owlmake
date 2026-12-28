# Rows come out in another order where a subquery without a GROUP BY stands after a pattern it shares a variable with

Suggested priority: low

Found while fixing #358.

## What happens

`om query` gives the rows of a query without an `ORDER BY` in the order ROBOT gives them. It does not where the query holds a subquery that has no `GROUP BY`, and either

- the subquery stands after a pattern it shares a variable with, or
- a `FILTER` outside the subquery tests a variable the subquery shows.

The rows are the right ones, in an order that has nothing to do with ROBOT's. A query whose subquery comes first, or groups, or has a `LIMIT`, is in ROBOT's order. So is one whose subquery works a value out in its `SELECT`.

## What should happen

The rows come out in the order ROBOT gives them. ROBOT asks such a subquery once for each solution found so far, with the shared variables filled in, as it does a plain pattern. So its patterns are ordered as if they stood in the outer query, with the variables the subquery does not show under names of their own.

## Who is affected

A repository that commits or compares the table such a query writes. The table differs from ROBOT's in the order of its rows only.

## How to reproduce

Take any ontology with a few dozen classes that have labels and definitions, and run

    PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
    PREFIX obo: <http://purl.obolibrary.org/obo/>
    SELECT * WHERE {
      ?s rdfs:label ?l
      { SELECT DISTINCT ?s WHERE { ?s obo:IAO_0000115 ?d } }
    }

with `om query --query q.rq out.tsv` and with `robot query --query q.rq out.tsv`. The two files have the same lines in another order.
