# An OBO file with old Mac line ends is read as one line

Suggested priority: low

Found while fixing #902.

## What happens

An OBO file whose lines end in a lone carriage return (CR), as very old Mac programs wrote them, is read as a single line. The result is an ontology with no terms and a format version that holds the whole file. The command succeeds.

## What should happen

ROBOT 1.9.11 reads the lines as lines, and the terms are there.

## Who is affected

Very few: hardly any program writes such files today.

## How to reproduce

```
printf 'format-version: 1.2\rontology: x\r\r[Term]\rid: X:1\rname: one\r' > cr.obo
om convert -i cr.obo -o out.ofn
```
