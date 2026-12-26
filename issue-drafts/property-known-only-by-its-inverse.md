# A property known only as the inverse of another is read as an annotation property

Suggested priority: medium

## What happens

Where the only thing an RDF file says of a property is that it is the inverse of another (`owl:inverseOf`), its values are read as annotations. The individuals they are about are not declared.

## What should happen

A property with an inverse is an object property. ROBOT 1.9.11 declares both properties of the file below and writes `ObjectPropertyAssertion(ex:p ex:x ex:y)` and `ObjectPropertyAssertion(ex:q ex:x ex:z)`. owlmake writes two annotations.

## Who is affected

Anyone who reads RDF that leaves out the declarations, for instance a part of an ontology without the file that declares its properties. Like #726, which was about `rdfs:range`.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
ex:o a owl:Ontology .
ex:p owl:inverseOf ex:q .
ex:x ex:p ex:y ; ex:q ex:z .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
