# What an ontology says of itself with an object or data property is written as an annotation

Suggested priority: low

## What happens

Where an RDF file describes its ontology with a property it declares as an object or a data property, owlmake puts the value in the ontology's header as an annotation. The same happens to a value inside an `owl:Axiom` block that annotates an axiom.

## What should happen

ROBOT 1.9.11 takes the ontology's address for an individual: for the file below it writes `Declaration(NamedIndividual(ex:o))` and `ObjectPropertyAssertion(ex:p ex:o ex:y)`. Inside an `owl:Axiom` block it does something less useful: it drops the annotation from the axiom and makes a statement about an unnamed individual. It is worth deciding whether to follow it there.

## Who is affected

The W3C's SHACL vocabulary, which uses two such properties about itself: 8 lines of its conversion differ. Otherwise rare.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:o a owl:Ontology ; ex:p ex:y .
ex:p a owl:ObjectProperty .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
