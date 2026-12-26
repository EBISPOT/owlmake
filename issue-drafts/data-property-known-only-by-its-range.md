# A property known to hold data only by its range is read as an annotation property, so its values are not data

Suggested priority: medium

## What happens

An RDF file can leave open what kind of property `d` is, by typing it `rdf:Property` or not at all, and still say that its range is `rdfs:Literal` or a datatype such as `xsd:string`. owlmake reads such a property as an annotation property. Its values become annotations, and a statement that it is a subproperty of another becomes one between annotation properties:

```
AnnotationAssertion(:d :x "v")
SubAnnotationPropertyOf(:d :e)
```

## What should happen

ROBOT 1.9.11 takes a property with such a range for a data property, declares it, and reads its values as data:

```
Declaration(DataProperty(:d))
Declaration(NamedIndividual(:x))
DataPropertyAssertion(:d :x "v")
SubDataPropertyOf(:d :e)
```

A subproperty of a property with such a range is also written with `SubDataPropertyOf`, even when it has no range of its own.

## Who is affected

Anyone who converts, merges or imports a vocabulary written this way. In the Dublin Core terms file (https://www.dublincore.org/specifications/dublin-core/dcmi-terms/dublin_core_terms.ttl), ROBOT writes 100 data property assertions and 10 subproperty axioms between data properties, and owlmake writes none of them. #511 is a neighbouring case, where the property is declared a data property.

## How to reproduce

`om convert -i in.ttl -o out.ofn` and the same with `robot`, for:

```turtle
@prefix : <http://ex.org/#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
<http://ex.org/o> a owl:Ontology .
:d a rdf:Property ; rdfs:range rdfs:Literal ; rdfs:subPropertyOf :e .
:e a rdf:Property ; rdfs:range rdfs:Literal .
:x :d "v" .
```
