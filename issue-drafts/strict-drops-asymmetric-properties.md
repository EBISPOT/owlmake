# Decide: with --strict, keep that a property is asymmetric, where ROBOT drops it

Suggested priority: low

Found while fixing #801.

## What happens

With `--strict`, ROBOT 1.9.11 leaves out that a property is asymmetric, reflexive or irreflexive if the file says so before it says that the property is an object property. No message is given. owlmake keeps it:

```
AsymmetricObjectProperty(ex:p)
```

Symmetric, transitive and inverse functional properties are kept by both tools, and so are all of them without `--strict`.

## What should happen

This is the owner's decision. Following ROBOT would lose a statement that the file makes. If owlmake keeps it, this can be closed.

## Who is affected

Only runs with `--strict` on RDF files that state the types in that order. No real one is known.

## How to reproduce

Save as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:o a owl:Ontology .
ex:p a owl:AsymmetricProperty , owl:ObjectProperty .
```

```
om --strict convert -i in.ttl -o out.ofn
robot --strict convert -i in.ttl -o out.ofn
```
