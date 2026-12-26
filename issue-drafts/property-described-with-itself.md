# In RDF/XML, a property used to describe itself is written without its type

Suggested priority: low

## What happens

Where a property that has a kind only by its use describes itself, as `dcterms:issued dcterms:issued "2000-07-11"` does in Dublin Core, the block that holds the value is written as `<NamedIndividual>` alone.

## What should happen

ROBOT 1.9.11 names the property's type on that block as well:

```xml
<DatatypeProperty rdf:about="http://example.org/issued">
    <rdf:type rdf:resource="http://www.w3.org/2002/07/owl#NamedIndividual"/>
```

The content is the same either way, since the property is declared elsewhere in the file. The same goes for an annotation property (`dcterms:description`), whose block ROBOT writes as `<AnnotationProperty>` and owlmake as `<rdf:Description>`.

## Who is affected

Dublin Core terms, where these two blocks are the only differences left in RDF/XML.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:issued a rdf:Property ; rdfs:range rdfs:Literal ; ex:issued "2008" .
```

```
om convert -i in.ttl -o out.owl
robot convert -i in.ttl -o out.owl
```
