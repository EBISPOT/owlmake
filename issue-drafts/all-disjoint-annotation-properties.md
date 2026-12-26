# A list of disjoint annotation properties is read as object properties, where ROBOT reads data properties

Suggested priority: low

## What happens

An RDF file can say that several properties are disjoint with one `owl:AllDisjointProperties` list. If the properties are annotation properties, owlmake writes

```
DisjointObjectProperties(:p :q :r)
```

## What should happen

ROBOT 1.9.11 writes

```
DisjointDataProperties(:p :q :r)
```

Neither is right as OWL, since annotation properties cannot be disjoint. ROBOT takes any list whose first property is not an object property for data properties.

## Who is affected

Files with such a list over annotation properties. None is known; found while fixing #704, which is about the two-property form `owl:propertyDisjointWith`.

## How to reproduce

`om convert -i in.ttl -o out.ofn` and the same with `robot`, for:

```turtle
@prefix : <http://ex.org/#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://ex.org/o> a owl:Ontology .
:p a owl:AnnotationProperty . :q a owl:AnnotationProperty . :r a owl:AnnotationProperty .
[ a owl:AllDisjointProperties ; owl:members ( :p :q :r ) ] .
```
