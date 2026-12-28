# An OBO property value with a datatype that does not exist is accepted, where ROBOT stops

Suggested priority: low
Found while fixing #960.

## What happens

In an OBO file, `property_value: X:p "v" foo` gives the value the datatype `foo`. owlmake reads the file and writes `"v"^^<…foo>`. The same goes for `X:dt`, `rdf:langString` and an empty datatype (`""`).

## What should happen

ROBOT 1.9.11 refuses the file with `foo is not a built in datatype!`.

## Who is affected

Anyone with a typing mistake in the datatype of a `property_value:`. owlmake hides the mistake.

## How to reproduce

`in.obo`:

    format-version: 1.2
    ontology: x

    [Term]
    id: X:1
    name: one
    property_value: X:p "v" foo

Then `om convert -i in.obo -o out.ofn`, and the same with `robot`.
