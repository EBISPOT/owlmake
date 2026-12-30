`om sssom convert` to JSON writes the confidence of a mapping as a text

## What happens

`om sssom convert x.sssom.tsv --output-format json` writes `"confidence": "0.9"`. sssom writes the number, `"confidence": 0.9`. The keys of the document and of each mapping are in another order too, and a `curie_map` is added that sssom leaves out here.

## What should happen

The confidence should be a number, and the document the one sssom writes.

## Who is affected

A program that reads the JSON and compares or sorts by confidence: as texts, `"0.9"` and `"0.10"` are in the wrong order. No repository is known to make this file in its build.

Suggested priority: low

Compared with: the sssom of ODK 1.7 (`obolibrary/odkfull:v1.7`), one set of mappings.
