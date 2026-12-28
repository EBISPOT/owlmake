# `query --query FILE OUTPUT -o x.ofn` also writes the ontology to `x.ofn`

Suggested priority: low

Found while fixing #929.

## What happens

`query` is given its queries with an output each, and a `-o` as well. `om query` writes the ontology it read to the `-o` file. It does so by hand and in a recipe.

## What should happen

ROBOT 1.9.11 writes the results of the queries and no `-o` file: it writes the ontology there only after an `--update`.

## Who is affected

A line with a `-o` it does not need. It gets one file more than with ROBOT. In a recipe whose target is that file, the target exists where make leaves none.

## How to reproduce

`some.rq`: `SELECT ?s WHERE { ?s ?p ?o }`, and any ontology as `a.ofn`:

```
om query -i a.ofn --query some.rq s.csv -o x.ofn
```

Then look for `x.ofn`.
