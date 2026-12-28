# An OBO definition whose quote is not closed is dropped without a message

Suggested priority: medium

Found while fixing #902.

## What happens

`def: "unclosed []` in an OBO file, with no second quote, is left out of the ontology. Nothing is said, and the command succeeds.

## What should happen

ROBOT 1.9.11 takes the rest of the line as the definition: `unclosed []`. owlmake should do the same, or refuse the file and name the line. Losing the text silently is the worst of the three.

## Who is affected

People who edit OBO files by hand: one missing quote loses a definition.

## How to reproduce

```
format-version: 1.2
ontology: x

[Term]
id: X:1
name: one
def: "unclosed []
```

```
om convert -i quote.obo -o out.ofn
```

`out.ofn` has no definition for `X:1`.
