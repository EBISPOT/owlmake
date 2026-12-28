# A bare OBO name that is a parent in one term and a tag in another gets another address than in ROBOT

Suggested priority: low
Found while fixing #960.

## What happens

If a term says `is_a: foo` and another has the unknown tag `foo: bar`, owlmake makes the parent the class `http://purl.obolibrary.org/obo/x#foo`, where `x` is the ontology.

## What should happen

ROBOT 1.9.11 makes it `http://www.geneontology.org/formats/oboInOwl#foo`, the address it gives the tag.

## Who is affected

An OBO file whose parent has no prefix and the name of a tag nobody defined. It is mostly seen in files with mistakes.

## How to reproduce

`in.obo`:

    format-version: 1.2
    ontology: x

    [Term]
    id: X:1
    name: one
    is_a: foo

    [Term]
    id: X:2
    name: two
    foo: bar

Then `om convert -i in.obo -o out.ofn`, and the same with `robot`.
