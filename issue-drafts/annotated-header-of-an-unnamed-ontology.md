# An annotation on the header of an ontology without an address is lost when RDF is read

Suggested priority: low

## What happens

Where an RDF file's ontology has no address of its own, and an `owl:Axiom` block annotates something its header says, that annotation is dropped.

## What should happen

ROBOT 1.9.11 keeps it: `Annotation(Annotation(rdfs:label "why") rdfs:comment "1")` in the header, where owlmake writes `Annotation(rdfs:comment "1")`.

## Who is affected

Few: an ontology without an address rarely has an annotated header.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
_:o a owl:Ontology ; rdfs:comment "1" .
ex:A a owl:Class .
[] a owl:Axiom ;
  owl:annotatedSource _:o ; owl:annotatedProperty rdfs:comment ; owl:annotatedTarget "1" ;
  rdfs:label "why" .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
