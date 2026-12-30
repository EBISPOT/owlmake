A query with a choice of two properties, `?s :label|:name ?v`, gives an answer once where both properties have the same value

## What happens

`om query` drops an answer of a property path with `|` where both sides give the same one. Over

```
:a a owl:Class ; :label "x" ; :name "x" .
```

the query `SELECT ?s ?v { ?s :label|:name ?v }` gives one row, and ROBOT gives two. The same query with a count, `SELECT ?s (COUNT(?v) AS ?n) { ?s :label|:name ?v } GROUP BY ?s`, says 1 where ROBOT says 2.

It is so for `:label|:label` and for a path with more after it (`(:label|:name)/:p`) too. In a build that emulates an ODK release, where the ontology has a number written in two ways, such as `1` and `01`, most queries ask for each side by itself, and there the rows are ROBOT's.

The cause is in `deps/spareval/src/eval.rs`: each arm for `PropertyPath::Alternative` goes through `hash_deduplicate`.

## What should happen

Two rows, and a count of 2. The SPARQL 1.1 standard defines `|` as the union of the two sides (section 18.4), and a union keeps what both sides give. ROBOT is right here, so this is no fault to put into the list of emulated behaviour. A path with `*`, `+` or `?` gives each answer once by the same standard, and is to stay as it is.

## Who is affected

Queries that ask for a label by one of several properties and list or count what they find, over terms that have the same text under two of them. A list with `SELECT DISTINCT` is the same either way. No repository was seen to have a different file because of it.

Suggested priority: low

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`, with the queries above. Of 1,382 generated queries with such a path, over one small ontology with numbers written in two ways and under the emulation of ODK 1.7, 1,262 give ROBOT's rows, 105 give every one of them but some too few times, and 15 give other rows. The 15 were not looked at.
