# In OBO, a `property_value:` with a quoted value and no datatype is read as text, where ROBOT reads an identifier

Suggested priority: low

Found while fixing #937.

## What happens

A `property_value:` line names a property, a value and the value's datatype: `property_value: X:p "closed" xsd:string`. Where the datatype is left out, owlmake reads the quoted value as a text.

## What should happen

ROBOT 1.9.11 takes such a value for an identifier, quoted or not. `"closed"` becomes the address `http://purl.obolibrary.org/obo/x#closed`, where `x` is the ontology's name. Where the value holds a space, ROBOT refuses the whole file ("INVALID ONTOLOGY FILE ERROR").

The OBO format asks for a datatype after a quoted value, so the file is wrong either way. It is worth deciding whether to read the identifier as ROBOT does, or to refuse the line by name. What owlmake does now says nothing to the person whose file it is.

## Who is affected

Anyone with a hand-edited OBO file where the datatype was forgotten. Of 57 small OBO files with quotes in odd places, this is the difference in 15 of the 16 that do not agree with ROBOT.

## How to reproduce

Save this as `in.obo`:

```
format-version: 1.2
ontology: x

[Term]
id: X:1
name: one
property_value: X:p "closed"
```

```
om convert -i in.obo -o out.ofn
robot convert -i in.obo -o out.ofn
```

owlmake writes `"closed"` as the annotation's value, ROBOT `<http://purl.obolibrary.org/obo/x#closed>`. With `"two words"` for the value, ROBOT refuses the file and owlmake converts it.
