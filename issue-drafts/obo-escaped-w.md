# `\W` in a quoted OBO text is read as the letter W, where ROBOT reads a space

Suggested priority: low
Found while fixing #960.

## What happens

OBO has the escape `\W` for a space. In a definition, `"a\Wb"` is read as `aWb`. The same goes for a quoted `property_value:`. In an unquoted value, such as `name:`, owlmake reads it as a space.

## What should happen

ROBOT 1.9.11 reads `a b`.

## Who is affected

OBO files that use `\W` between quotes. None is known.

## How to reproduce

`in.obo`:

    format-version: 1.2
    ontology: x

    [Term]
    id: X:1
    name: one
    def: "a\Wb" []

Then `om convert -i in.obo -o out.ofn`, and the same with `robot`. The quoted texts are read by `parse_quoted` in `src/io/obo.rs`, which has a list of escapes of its own beside `unescape_obo`.
