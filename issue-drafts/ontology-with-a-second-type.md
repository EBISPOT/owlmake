# An RDF file whose ontology has a second type cannot be read at all

Suggested priority: medium

## What happens

Where an RDF file says that its ontology is also something else, for example `<http://example.org/o> a owl:Ontology, voaf:Vocabulary`, every command stops with "Invalid annotation found" and exit status 1. Nothing is written. A type of `owl:Thing`, or of a class the file declares, does the same. `owl:NamedIndividual` is accepted.

## What should happen

ROBOT 1.9.11 reads the file and writes the ontology.

## Who is affected

Anyone who reads or imports a published vocabulary that describes itself this way. SOSA (`http://www.w3.org/ns/sosa/`) and SIOC (`http://rdfs.org/sioc/ns`) both fail, out of 19 vocabularies tried. Not yet seen in an ontology repository, which would make it high.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://example.org/o> a owl:Ontology, ex:Vocabulary .
ex:A a owl:Class .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
