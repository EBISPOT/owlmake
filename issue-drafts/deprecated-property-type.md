# A property typed owl:DeprecatedProperty is read as an individual of a class

## What happens

A document says `P a owl:DeprecatedProperty`. owlmake reads
`Declaration(Class(owl:DeprecatedProperty))`, `Declaration(NamedIndividual(P))`
and `ClassAssertion(owl:DeprecatedProperty P)`.

## What should happen

As ROBOT 1.8.1 (ODK odklite v1.2.30): `AnnotationAssertion(owl:deprecated P "true"^^xsd:boolean)`,
and no class or individual declaration. (`owl:DeprecatedClass` is probably read
the same way; that was not measured.)

## Who is affected

Nobody known. Found while measuring #173 on small variants; OBO ontologies
state deprecation with `owl:deprecated` directly.
