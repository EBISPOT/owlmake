# A comment on a data property value of an ontology is kept, where ROBOT drops it

Suggested priority: low
Found while fixing #705.

## What happens

An RDF file gives its ontology a value of a data property, and an `owl:Axiom` block
puts a comment on that value. owlmake reads
`DataPropertyAssertion(Annotation(rdfs:comment "cc") :dp :o "v")`.

## What should happen

ROBOT 1.9.11 reads `DataPropertyAssertion(:dp :o "v")` and drops the comment without
a message. It keeps the comment where the subject is any other individual. Keeping
what the file says may be the better answer; it is a difference to decide on.

## Who is affected

Only an ontology whose header has a value of a data property, with an annotation on
that value.

## How to reproduce

```turtle
@prefix : <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://example.org/o> a owl:Ontology ; :dp "v" .
[] a owl:Axiom ; owl:annotatedSource <http://example.org/o> ;
   owl:annotatedProperty :dp ; owl:annotatedTarget "v" ; rdfs:comment "cc" .
:dp a owl:DatatypeProperty .
```

`robot convert -i x.ttl -f ofn -o robot.ofn` and `om convert -i x.ttl -f ofn -o om.ofn`.
