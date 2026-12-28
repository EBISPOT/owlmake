# A query writes `+5` as `5`, and `SUBSTR` from before the first character gives nothing

Suggested priority: low
Found while fixing #705.

## What happens

| Expression | ROBOT 1.9.11 | owlmake |
|---|---|---|
| `+5` | `+5` | `5` |
| `+5.5` | `+5.5` | `5.5` |
| `SUBSTR("abcdef", 0)` | `"abcde"` | nothing |
| `SUBSTR("abcdef", -1)` | `"abcd"` | nothing |
| `SUBSTR("abcdef", -1, 4)` | `"ab"` | nothing |
| `SUBSTR("abcdef", 2.6)` | `"cdef"` | nothing |

## What should happen

The values in the ROBOT column.

## Who is affected

A query that writes a number with a plus sign, or takes a part of a text from a
place it computes. No query of a repository that does either has been seen.

## How to reproduce

`om query -i x.ofn -f tsv --query q.rq out.tsv`, and the same with `robot`, over any
ontology, where `q.rq` is `SELECT (+5 AS ?a) (SUBSTR("abcdef", 0) AS ?b) WHERE { }`.
