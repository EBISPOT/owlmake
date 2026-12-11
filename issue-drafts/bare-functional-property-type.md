# A property typed only owl:FunctionalProperty is read as a functional object property

## What happens

A Turtle or RDF/XML document says `P a owl:FunctionalProperty` and nothing else
that gives `P` a kind. owlmake reads `Declaration(ObjectProperty(P))` and
`FunctionalObjectProperty(P)`. A later `query --update` that inserts
`?y rdfs:subPropertyOf P` therefore writes `SubObjectPropertyOf(?y P)`.

## What should happen

As ROBOT 1.8.1 (ODK odklite v1.2.30): the statement cannot be read — ROBOT
reports "Input ontology contains 1 triple(s) that could not be parsed" naming
it — and `P` gets no kind from it. After the update both properties are
annotation properties, `SubAnnotationPropertyOf(?y P)`, and there is no
functional axiom.

## Who is affected

Nobody known. Found while measuring #173 on small variants.
