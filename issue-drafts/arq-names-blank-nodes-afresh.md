# `om arq` gives blank nodes other names every time it runs

Suggested priority: low

Found while fixing #123.

## What happens

A blank node in a table that `om arq` writes is named by a random number, `_:fb7aecca8e990047bae56e31042a7fc2`. Run again on the same files, the same query names it otherwise. The rows are right.

`om query` numbers blank nodes in the order the rows first have them, `_:b0`, `_:b1`, …, so its table is the same each time.

## What should happen

The same query over the same data writes the same bytes, with the names `om query` gives.

## Who is affected

A build step that writes the output of `arq` to a file with blank nodes in it: the file changes in every build, and with it everything made from it.

## How to reproduce

Write `in.ttl` with `<http://x.org/a> <http://x.org/p> [ <http://x.org/r> 1 ] .` and `q.rq` with `SELECT ?x WHERE { ?s <http://x.org/p> ?x }`, and run `om arq --data in.ttl --query q.rq` twice.
