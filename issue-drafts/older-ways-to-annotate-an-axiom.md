# An annotation on an axiom written with rdf:Statement, or nested with owl:Axiom, is misread

Suggested priority: low

## What happens

Two less usual ways to annotate in RDF are read as descriptions of an unnamed individual, which leaves odd annotations in the output:

- a block typed `rdf:Statement` in place of `owl:Axiom` adds annotations under `rdf:subject` and `rdf:predicate`, which are declared as annotation properties;
- an annotation on an annotation, where the inner block is typed `owl:Axiom` in place of `owl:Annotation`, is taken off the annotation it belongs to.

## What should happen

For the file below ROBOT 1.9.11 adds no `rdf:subject` or `rdf:predicate`. Where the inner block is an `owl:Axiom` it writes the annotation inside the other one: `AnnotationAssertion(Annotation(Annotation(rdfs:label "because") rdfs:comment "why") rdfs:label ex:A "a")`.

## Who is affected

Files written by hand or by old programs. Not seen in a real ontology.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:o a owl:Ontology .
ex:A a owl:Class ; rdfs:label "a" .
[] a rdf:Statement ;
  rdf:subject ex:A ; rdf:predicate rdfs:label ; rdf:object "a" ;
  rdfs:comment "why" .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
