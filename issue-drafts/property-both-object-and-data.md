# Two properties declared as both object and data properties get one axiom, where ROBOT writes two

Suggested priority: low

## What happens

`:p owl:equivalentProperty :q` in an RDF file, where `:p` and `:q` are each declared an object property and a data property: owlmake writes one axiom, of the kind the file declares last. The example below gives `EquivalentDataProperties(:p :q)`; with the two kinds declared the other way round it gives `EquivalentObjectProperties(:p :q)`. The same goes for `owl:propertyDisjointWith`.

## What should happen

ROBOT 1.9.11 writes both, whatever the order:

```
EquivalentObjectProperties(:p :q)
EquivalentDataProperties(:p :q)
```

## Who is affected

Files that declare the same property as two kinds, which OWL 2 DL does not allow. No real file is known. #517 is about other axioms of properties declared twice.

## How to reproduce

`om convert -i in.ttl -o out.ofn` and the same with `robot`, for:

```turtle
@prefix : <http://ex.org/#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://ex.org/o> a owl:Ontology .
:p a owl:ObjectProperty, owl:DatatypeProperty .
:q a owl:ObjectProperty, owl:DatatypeProperty .
:p owl:equivalentProperty :q .
```
