# In RDF/XML, an individual of the type rdfs:Resource is written under that type

Suggested priority: low

## What happens

An individual that is both `owl:NamedIndividual` and an `rdfs:Resource` is written as an `<rdfs:Resource>` element with `owl:NamedIndividual` as its second type.

## What should happen

ROBOT 1.9.11 writes them the other way round: an `<owl:NamedIndividual>` element with `rdfs:Resource` as the second type. The content is the same.

## Who is affected

The W3C's Open Annotation vocabulary (`https://www.w3.org/ns/oa.ttl`), where this makes 12 lines differ, the only ones left.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:o a owl:Ontology .
ex:x a owl:NamedIndividual, rdfs:Resource .
```

```
om convert -i in.ttl -o out.owl
robot convert -i in.ttl -o out.owl
```
