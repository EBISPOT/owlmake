# An axiom that uses an incomplete RDF node is dropped without a message, where ROBOT keeps it with an error class

Suggested priority: low

## What happens

Some RDF nodes stand where a class or a data range is wanted and do not say which one they are. owlmake drops the axiom that uses such a node and says nothing. Three cases were seen:

1. A restriction that names no property: `:A rdfs:subClassOf [ a owl:Restriction ; owl:minCardinality 2 ]`.
2. A data range with nothing in it: `:d rdfs:range [ a rdfs:Datatype ]`, and the same node used in `d some …`.
3. A complete cardinality restriction on an object property that no axiom uses. Nothing is lost from an axiom, but ROBOT still writes the cardinality as an annotation of the node, and owlmake does not.

A node that is read as one expression and also states a cardinality is another matter: #690 decided to leave that cardinality out and name it in the message, where ROBOT writes it as an annotation.

## What should happen

ROBOT 1.9.11 keeps the axiom, puts a made-up class or datatype in the place of the node, and logs an error that names it:

```
SubClassOf(:A <http://org.semanticweb.owlapi/error#Error1>)
DataPropertyRange(:d <http://org.semanticweb.owlapi/error#Error1>)
```

In case 3 it writes `AnnotationAssertion(owl:minCardinality _:genid2147483648 "1"^^xsd:nonNegativeInteger)`.

At the least, owlmake should say that it left something out.

## Who is affected

Damaged or hand-edited RDF files. None is known. #47 is a related case, where ROBOT's own output makes it use the same made-up datatypes.

## How to reproduce

`om convert -i in.ttl -o out.ofn` and the same with `robot`, for this file with one of the three last lines at a time:

```turtle
@prefix : <http://ex.org/#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
<http://ex.org/o> a owl:Ontology .
:A a owl:Class . :d a owl:DatatypeProperty . :p a owl:ObjectProperty .

:A rdfs:subClassOf [ a owl:Restriction ; owl:minCardinality 2 ] .
:d rdfs:range [ a rdfs:Datatype ] .
[] a owl:Restriction ; owl:onProperty :p ; owl:minCardinality "1"^^xsd:nonNegativeInteger .
```
