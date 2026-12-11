# A property with only a domain or range becomes an object property when an update makes it a super-property

## What happens

`query --update` inserts `?y rdfs:subPropertyOf P`, where the only other thing
the ontology says of `P` is `P rdfs:domain C` (no type, no use as a predicate).
owlmake writes `Declaration(ObjectProperty(P))`, `Declaration(ObjectProperty(?y))`,
`SubObjectPropertyOf(?y P)` and `ObjectPropertyDomain(P C)`.

## What should happen

As ROBOT 1.8.1 (ODK odklite v1.2.30): both are annotation properties —
`Declaration(AnnotationProperty(...))` for each, `SubAnnotationPropertyOf(?y P)`
and `AnnotationPropertyDomain(P C)`. A domain or a range alone does not make a
property an object property.

Reproduction: a Turtle file with one class `PR_1`, one
`PR_1 oboInOwl:hasSynonymType pr:Gene-based` statement,
`oboInOwl:SynonymTypeProperty rdfs:domain PR_1`, and the update from #173.

## Who is affected

Nobody known. Found while measuring #173 on small variants; no repository's
build is known to depend on it.
