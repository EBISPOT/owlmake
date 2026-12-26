# A cardinality on a property that nothing declares is kept, where ROBOT replaces it with an error class

Suggested priority: low

## What happens

`A subClassOf (p min 1)` in an RDF file, with `p` declared nowhere: owlmake takes `p` for an object property and writes `SubClassOf(:A ObjectMinCardinality(1 :p))`. The same goes for the maximum and the exact cardinality.

## What should happen

This is the owner's decision, as for #515. ROBOT 1.9.11 cannot tell what kind of property `p` is. It puts a made-up class in the place of the restriction and logs an error:

```
SubClassOf(:A <http://org.semanticweb.owlapi/error#Error1>)
AnnotationAssertion(owl:minCardinality _:genid2147483648 "1"^^xsd:nonNegativeInteger)
```

owlmake keeps what the file meant; ROBOT loses it. Since #704, owlmake makes that class itself where the property is declared an annotation property, so following ROBOT here too is a small change (`Order::translate_class` in `src/io/rdfxml/order.rs`).

## Who is affected

RDF files with cardinality restrictions and missing property declarations: a fragment of an ontology, or the result of a query that did not copy the declarations.

## How to reproduce

`om convert -i in.ttl -o out.ofn` and the same with `robot`, for:

```turtle
@prefix : <http://ex.org/#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
<http://ex.org/o> a owl:Ontology .
:A a owl:Class ;
   rdfs:subClassOf [ a owl:Restriction ; owl:onProperty :p ; owl:minCardinality "1"^^xsd:nonNegativeInteger ] .
```
