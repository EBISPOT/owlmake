# Some statements about a property that is both an object and a data property are read for the wrong kind

Suggested priority: medium

Found while fixing #758.

## What happens

In an RDF file one property can be both an object and a data property. Where the file declares it as both, or gives a data property an `owl:inverseOf`, owlmake reads its values as ROBOT does. In other cases it does not:

- A data property that is also declared symmetric, transitive or the like, which makes it an object property too, has its texts and numbers turned into annotations.
- Where a data property is below an object property, an axiom that places a third property below it can come out as one about object properties.
- Where an object property is limited to values of a data type in one place, a limit on the number of its values elsewhere can come out as one about a data property.

No message is given.

## What should happen

For the file below:

| ROBOT 1.9.11 | owlmake |
|---|---|
| `DataPropertyAssertion(ex:opposite ex:x "y")` | `AnnotationAssertion(ex:opposite ex:x "y")` |
| `SubDataPropertyOf(ex:adjusted ex:pvalue)` | `SubObjectPropertyOf(ex:adjusted ex:pvalue)` |
| `SubClassOf(ex:A ObjectMaxCardinality(1 ex:effect))` | `SubClassOf(ex:A DataMaxCardinality(1 ex:effect))` |

The order of the statements matters for the last two, and for both tools.

## Who is affected

OWL 2 DL does not allow such a property, but published files have them. In the OWL file of the Biolink Model, 24 values of `biolink:opposite_of` become annotations, 19 sub-property axioms are of the wrong kind, and so are 4 limits on a number of values. #731 is about equivalent properties of two kinds, and #517 about where the annotations of such a property are written.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
ex:o a owl:Ontology .
ex:opposite a owl:DatatypeProperty , owl:SymmetricProperty .
ex:x ex:opposite "y" .
ex:adjusted a owl:DatatypeProperty ; rdfs:subPropertyOf ex:pvalue .
ex:slot a owl:ObjectProperty .
ex:pvalue a owl:DatatypeProperty ; rdfs:subPropertyOf ex:slot .
ex:effect a owl:ObjectProperty ; rdfs:subPropertyOf ex:slot .
ex:A a owl:Class ; rdfs:subClassOf
  [ a owl:Restriction ; owl:onProperty ex:effect ; owl:someValuesFrom xsd:string ] ,
  [ a owl:Restriction ; owl:onProperty ex:effect ; owl:maxCardinality 1 ] .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```

The Biolink file is at https://raw.githubusercontent.com/biolink/biolink-model/master/project/owl/biolink_model.owl.ttl.
