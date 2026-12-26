# A restriction that an RDF file types as "owl:Class" loses its axiom without a message

Suggested priority: medium

## What happens

An RDF file can write `A subClassOf (r some B)` with the node of the restriction typed `owl:Class` instead of `owl:Restriction`. owlmake drops the whole axiom and says nothing. Cardinalities and `hasValue` are lost the same way.

With no type at all on the node, or with both types, owlmake reads the axiom.

## What should happen

ROBOT 1.9.11 keeps the axiom:

```
SubClassOf(:A ObjectSomeValuesFrom(:r :B))
```

## Who is affected

RDF files made by hand or by a script that types every class expression `owl:Class`. No real ontology is known to do it, but the loss is silent.

## How to reproduce

`om convert -i in.ttl -o out.ofn` and the same with `robot`, for:

```turtle
@prefix : <http://ex.org/#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://ex.org/o> a owl:Ontology .
:A a owl:Class . :B a owl:Class . :r a owl:ObjectProperty .
:A rdfs:subClassOf [ a owl:Class ; owl:onProperty :r ; owl:someValuesFrom :B ] .
```
