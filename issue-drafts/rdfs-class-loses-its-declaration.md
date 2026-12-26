# A class that an RDF file types only as "rdfs:Class" loses its declaration

Suggested priority: medium

## What happens

RDF Schema has its own word for a class, `rdfs:Class`, and some published vocabularies use it instead of `owl:Class`. When owlmake reads such a file, a class that nothing else in the file uses as a class is not declared in the output. What is said about it, such as its label, stays, but its subject is no longer a class.

## What should happen

ROBOT 1.9.11 declares it, as it does for `owl:Class`:

```
Declaration(Class(:A))
```

## Who is affected

Anyone who converts, merges or imports a vocabulary written with `rdfs:Class`. The Dublin Core terms file (https://www.dublincore.org/specifications/dublin-core/dcmi-terms/dublin_core_terms.ttl) loses 10 class declarations.

## How to reproduce

`om convert -i in.ttl -o out.ofn` and the same with `robot`, for:

```turtle
@prefix : <http://ex.org/#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://ex.org/o> a owl:Ontology .
:A a rdfs:Class ; rdfs:label "a" .
```
