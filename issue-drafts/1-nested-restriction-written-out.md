# A restriction used in two axioms of a class is written out inside another expression, where ROBOT refers to its node

Suggested priority: low

## What happens

An RDF file may state the same restriction more than once, over several blank nodes. Where one of those nodes is used in an annotated axiom and also inside a larger expression of the same class, ROBOT writes the node once and refers to it from both places. owlmake refers to it from the axiom and writes the restriction out again inside the larger expression.

Both files hold the same axioms. The RDF/XML differs in five lines for each such expression.

`t1.ttl`:

```
@prefix : <http://example.org/t#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://example.org/t> a owl:Ontology .
:p a owl:ObjectProperty . :A a owl:Class . :C a owl:Class .
_:e a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :A .
_:f a owl:Restriction ; owl:onProperty :p ; owl:someValuesFrom :A .
_:o a owl:Class ; owl:intersectionOf ( :A _:e ) .
:C rdfs:subClassOf _:f ; owl:equivalentClass _:o ; owl:disjointWith _:e .
[] a owl:Axiom ; owl:annotatedSource :C ; owl:annotatedProperty owl:disjointWith ; owl:annotatedTarget _:e ; rdfs:comment "b" .
```

`om convert -i t1.ttl -o t1.owl` writes the restriction inside the `owl:intersectionOf`; ROBOT writes `<rdf:Description rdf:nodeID="genid3"/>` there. With `_:f` left out of the file the two are the same.

## What should happen

The intersection refers to the node, as ROBOT's does.

## Who is affected

An ontology read from RDF/XML or Turtle that was not written by ROBOT and has several blank nodes for one restriction. None is known. The axioms are right either way.

## Compared with

ROBOT 1.9.11, `convert` to RDF/XML. 20 of 200 random RDF/XML documents of 2 to 6 KB differ, all of them in this way; 7 of the 20 state no axiom twice.
