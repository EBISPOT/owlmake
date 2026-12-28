# `query` runs a query that stands beside `--update` or `--create-tdb true`, where ROBOT does not

Suggested priority: low

Found while fixing #958.

## What happens

- `query --update u.ru --query q.rq q.tsv -o u.ofn`: owlmake writes `q.tsv` and `u.ofn`.
  ROBOT 1.9.11 writes `u.ofn` alone, and says nothing of the query.
- `query --create-tdb true --tdb-directory db --query q.rq q.tsv`: owlmake writes `q.tsv`
  and no `db`. ROBOT writes `db` and no `q.tsv`.
- `query --create-tdb true --tdb-directory db` with no query: owlmake refuses it. ROBOT
  writes `db`.

## What should happen

This needs a decision. For the first, running both is more use than leaving a query out
without a word. For the other two, a later step may read `db`, and then owlmake has to
write it or to read the ontology in its place.

## Who is affected

A recipe that makes a TDB folder in one step and queries it in a later one. No such recipe
was looked for.

## How to reproduce

```
om query -i x.owl --create-tdb true --tdb-directory db
```
