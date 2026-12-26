# The annotation of a declaration is written twice in RDF/XML and Turtle where the same address is two things

Suggested priority: low

Found while fixing #759.

## What happens

Where one address is declared as two things, for instance a property and an individual, and one of the declarations has an annotation of its own, owlmake writes the `owl:Axiom` block with that annotation twice in RDF/XML and Turtle: once under each of the two.

## What should happen

ROBOT 1.9.11 writes the block once, under the declaration it is about.

## Who is affected

Files that use one address for two things and annotate the declaration itself. What the file says does not change, only its text, so it matters where a build is compared with an earlier one line by line.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:o a owl:Ontology .
ex:p a owl:ObjectProperty , owl:NamedIndividual .
[] a owl:Axiom ;
  owl:annotatedSource ex:p ;
  owl:annotatedProperty rdf:type ;
  owl:annotatedTarget owl:NamedIndividual ;
  rdfs:comment "why" .
```

```
om convert -i in.ttl -o out.owl
robot convert -i in.ttl -o out.owl
```

`grep -c '<owl:Axiom>' out.owl` gives 2 for owlmake and 1 for ROBOT.
