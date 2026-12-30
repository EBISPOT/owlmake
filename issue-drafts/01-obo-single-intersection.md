An OBO term with one `intersection_of` line loses it, and owlmake says nothing

## What happens

`om convert -i x.obo -o x.ofn` of a term that has a single `intersection_of` line writes nothing for that line, and ends well:

```
[Term]
id: X:1
intersection_of: X:2
```

ROBOT writes `EquivalentClasses(X_1 X_2)` and declares `X_2`.

## What should happen

The OBO format asks for two such lines or more, so the file is not proper. But a line must not go without a word: owlmake should read it as ROBOT does, or fail and name the term.

## Who is affected

Whoever edits an OBO file by hand and leaves a definition half finished. No released file is known to have one.

Suggested priority: low

Compared with: ROBOT 1.9.11 (`obolibrary/odkfull:v1.7`), one file.
