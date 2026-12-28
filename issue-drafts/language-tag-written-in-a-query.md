# A language tag written with capitals in a query comes out in lower case

Suggested priority: low

Found while fixing #560.

## What happens

A text with a language tag that the query itself writes, such as `"colour"@en-GB`, is written as `"colour"@en-gb` by `om query`, in a table and in a constructed graph alike.

A tag that comes from the ontology is in lower case in ROBOT's output as well, so only the ones a query writes differ.

## What should happen

The tag keeps the letters the query has, as in ROBOT: `"colour"@en-GB`.

## Who is affected

A repository whose query adds texts with a tag such as `en-GB` or `zh-Hans` and compares the file it makes. The two spellings mean the same language.

## How to reproduce

    SELECT ("x"@en-GB AS ?m) WHERE { }

with `om query --format tsv`: the cell is `"x"@en-gb`, where ROBOT 1.9.11 writes `"x"@en-GB`.
