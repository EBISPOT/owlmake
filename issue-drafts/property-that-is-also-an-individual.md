# The values of a property that is also declared as an individual or a class are read as annotations

Suggested priority: medium

## What happens

Where an RDF file declares a property twice, as an object or data property and also as an individual (`owl:NamedIndividual`) or a class, the property loses its kind:

- its values on individuals become annotations, so the individuals are not declared and a reasoner sees nothing;
- a maximum cardinality on such a data property becomes one on an object property.

No message is given.

## What should happen

ROBOT 1.9.11 keeps the property's kind: it writes `Declaration(NamedIndividual(ex:x))`, `Declaration(NamedIndividual(ex:y))` and `ObjectPropertyAssertion(ex:p ex:x ex:y)` for the file below, where owlmake writes `AnnotationAssertion(ex:p ex:x ex:y)`.

## Who is affected

Anyone whose ontology describes its own properties as individuals. A property given a type of the ontology's own (`ex:p a ex:Relation`), a restriction with "some", and a property hierarchy are read correctly. Different from #517 and #731, which are about a property of two property kinds.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:o a owl:Ontology .
ex:p a owl:ObjectProperty, owl:NamedIndividual .
ex:x ex:p ex:y .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```

For the cardinality: with `ex:d a owl:DatatypeProperty, owl:NamedIndividual`, a class below `[ a owl:Restriction ; owl:onProperty ex:d ; owl:maxCardinality 1 ]` gets `ObjectMaxCardinality(1 ex:d)` from owlmake and `DataMaxCardinality(1 ex:d)` from ROBOT.
