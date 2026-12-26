# An unnamed class or data range with the wrong type loses its axiom

Suggested priority: low

## What happens

An unnamed expression in an RDF file whose type does not fit what it describes is not read, and the axiom that uses it is dropped. Three cases were found: a restricted datatype (`owl:onDatatype`) or a datatype complement typed `owl:Class`, a union of classes typed `rdfs:Datatype`, and a union typed `owl:Restriction`.

## What should happen

ROBOT 1.9.11 goes by what the expression describes and keeps the axiom. For the file below it writes `SubClassOf(ex:A ObjectUnionOf(ex:B ex:C))`.

## Who is affected

Only RDF written by hand or by a faulty program. The common mistake, a restriction typed as a class, was #727 and is fixed.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:o a owl:Ontology .
ex:B a owl:Class .
ex:C a owl:Class .
ex:A a owl:Class ;
  rdfs:subClassOf [ a owl:Restriction ; owl:unionOf ( ex:B ex:C ) ] .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
