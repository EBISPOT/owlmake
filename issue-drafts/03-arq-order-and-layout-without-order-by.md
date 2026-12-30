# `om arq` lays out a constructed graph, and orders rows that nothing sorts, otherwise than Jena's `arq`

Suggested priority: low. What is said is the same; the bytes are not.

Compared with: Jena `arq` 6.2.0, `om arq` on this branch.

## What happens

- A `CONSTRUCT` is written one triple to a line with full IRIs. Jena writes Turtle: the
  prefixes of the query, then one block for each subject, with its columns lined up. For the
  graph `:c :first "é"` Jena writes `PREFIX :    <http://ex/>`, `PREFIX xsd: …`, an empty line
  and `:c      :first  "é" .`; owlmake writes
  `<http://ex/c> <http://ex/first> "é" .`
- A `SELECT` with no `ORDER BY` gives its rows in another order.

## What should happen

`om arq` should write the graph as Jena 6.2.0 does, since a recipe redirects it to a file that
a repository may commit. The order of the rows is that of Jena 6.2.0's own tables in memory,
which are not those of the Jena 3.17 that `om query` follows.

## Who is affected

A repository that commits what `arq` prints. A recipe that hands it on to another command is
not. The recipes seen so far use `arq` for a `CONSTRUCT` alone, so the layout is the part that
matters.

## Two things left as they are

- Times and dates with a timezone on one side only: of 1378 pairs, 13 are sorted the other way
  round. Jena answers most of them both ways, depending on which it is given first.
- `SUBSTR("abc", "-INF"^^xsd:double)` is `"ab"` in ROBOT, whose numbers wrap around, and `""`
  in owlmake.
