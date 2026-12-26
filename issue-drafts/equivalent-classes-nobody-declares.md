# An equivalence between two classes that nothing declares is kept, and also reported as not read

Suggested priority: low

## What happens

Where an RDF file says that two classes are equivalent and nothing else says that either is a class, owlmake reports the statement as one that could not be parsed, and also writes it: it declares both classes and adds the `EquivalentClasses` axiom.

## What should happen

One or the other. ROBOT 1.9.11 reports the statement and leaves it out. #735 is the same for properties.

## Who is affected

The Creative Commons vocabulary (`https://creativecommons.org/schema.rdf`), where 24 lines differ for this reason. Otherwise only RDF without declarations.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:o a owl:Ontology .
ex:A owl:equivalentClass ex:B .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
