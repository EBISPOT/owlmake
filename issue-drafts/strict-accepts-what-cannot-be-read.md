# With --strict, a file that ROBOT refuses is converted with statements missing

Suggested priority: low

## What happens

`--strict` should refuse an RDF file with a statement that cannot be read. For some statements owlmake drops them instead, writes the output and ends with status 0. One such is the range of a property that has no declared kind.

## What should happen

ROBOT 1.9.11 stops with "UNPARSED TRIPLES ERROR", names the statement, and ends with status 1.

ROBOT's `--strict` also takes the annotation off every annotated axiom and gives it to an unnamed individual. That looks like a fault in ROBOT and is probably not worth copying.

## Who is affected

Anyone who uses `--strict` as a check. No repository is known to.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:o a owl:Ontology .
ex:d a rdf:Property ; rdfs:range rdfs:Literal .
```

```
om --strict convert -i in.ttl -o out.ofn
robot --strict convert -i in.ttl -o out.ofn
```
