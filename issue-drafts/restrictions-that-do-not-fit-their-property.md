# Decide: keep a restriction whose values do not fit its property, where ROBOT garbles it

Suggested priority: low

Found while fixing #801.

## What happens

An object property has individuals as its values, not texts or numbers. Some RDF files still limit one to a data type, or limit a data property to a class. In two cases owlmake keeps what the file says and ROBOT 1.9.11 does not:

| The file says | ROBOT | owlmake |
|---|---|---|
| object property `p`, only `xsd:string` | `ObjectAllValuesFrom(ex:p xsd:string)`, and declares `xsd:string` a class | `DataAllValuesFrom(ex:p xsd:string)` |
| object property `p`, at most 1 `xsd:string` | a made-up class `error#Error2` in place of the restriction, and an error message | `DataMaxCardinality(1 ex:p xsd:string)` |
| data property `d`, at most 1 `ex:C` | the same, `error#Error1` | `ObjectMaxCardinality(1 ex:d ex:C)` |

In the first case ROBOT writes what owlmake does if the property is declared after the restriction, or if `owl:allValuesFrom` stands ahead of `owl:onProperty`. The minimum and the exact count behave as the maximum does.

## What should happen

This is the owner's decision, as for #734, which is the same question for a property nothing declares. owlmake keeps the meaning; ROBOT loses it. If owlmake is to follow ROBOT, `Order` in `src/io/rdfxml/order.rs` already knows which case it is in.

## Who is affected

Files with a mistake of this kind. Among about 80 published ontologies none was found.

## How to reproduce

Save as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
ex:o a owl:Ontology .
ex:p a owl:ObjectProperty . ex:d a owl:DatatypeProperty . ex:C a owl:Class .
ex:A a owl:Class ; rdfs:subClassOf
  [ a owl:Restriction ; owl:onProperty ex:p ; owl:allValuesFrom xsd:string ] ,
  [ a owl:Restriction ; owl:onProperty ex:p ; owl:maxQualifiedCardinality 1 ; owl:onDataRange xsd:string ] .
ex:B a owl:Class ; rdfs:subClassOf
  [ a owl:Restriction ; owl:onProperty ex:d ; owl:maxQualifiedCardinality 1 ; owl:onClass ex:C ] .
```

```
om convert -i in.ttl -o out.ofn
robot convert -i in.ttl -o out.ofn
```
