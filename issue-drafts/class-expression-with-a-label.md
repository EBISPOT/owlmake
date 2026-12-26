# An axiom is lost when the class expression in it has a label or a comment

Suggested priority: medium

## What happens

Where an unnamed class expression in an RDF file also has an annotation or a type of its own, the axiom that uses the expression is dropped, and so is the annotation. No message is given. A label on an unnamed class that no axiom uses is dropped as well.

## What should happen

ROBOT 1.9.11 keeps both. For the file below it writes `SubClassOf(ex:A ObjectSomeValuesFrom(ex:r ex:B))` and `AnnotationAssertion(rdfs:label _:genid2147483648 "x")`; owlmake writes neither.

## Who is affected

Anyone whose RDF file, usually one written by hand or by a program other than ROBOT, puts a label or a comment on a restriction, a union or another unnamed class. It is data loss, but no real ontology with this has been seen yet.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:o a owl:Ontology .
ex:r a owl:ObjectProperty .
ex:B a owl:Class .
ex:A a owl:Class ;
  rdfs:subClassOf [ a owl:Restriction ; owl:onProperty ex:r ; owl:someValuesFrom ex:B ; rdfs:label "x" ] .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
