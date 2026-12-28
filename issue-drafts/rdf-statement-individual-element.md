# In RDF/XML, an individual of a class of RDF's own is written with its two types the other way round

Suggested priority: low

Found while fixing #753.

## What happens

An individual with an address whose class is one of RDF's own, such as `rdf:Statement`,
`rdf:Alt` or `rdfs:Container`, comes out of owlmake as an element of that name that says inside that it is an `owl:NamedIndividual`:

```
<rdf:Statement rdf:about="http://example.org/s">
    <rdf:type rdf:resource="http://www.w3.org/2002/07/owl#NamedIndividual"/>
```

## What should happen

ROBOT 1.9.11 writes it as it writes any other individual, the class inside:

```
<owl:NamedIndividual rdf:about="http://example.org/s">
    <rdf:type rdf:resource="http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement"/>
```

Both say the same thing. Only the bytes differ, so it shows up in a diff.

## Who is affected

Files that describe statements with RDF's own words and give each description an address.
Not seen in a real ontology.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
ex:o a owl:Ontology .
ex:s a rdf:Statement ; rdfs:comment "why" .
```

```bash
om convert -i in.ttl -o out.owl
robot convert -i in.ttl -o out.owl
```
