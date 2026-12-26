# The RDFS vocabulary itself is written to RDF/XML with prefixes that ROBOT leaves out

Suggested priority: low

## What happens

Where the ontology's address is the RDFS vocabulary's own, `rdfs:` terms are the document's default names. owlmake writes them with the prefix (`<rdfs:domain …>`), which means the same.

## What should happen

ROBOT 1.9.11 writes them without it (`<domain …>`). For the RDF vocabulary it does the same with names of attributes, which gives `<owl:Ontology about="…">`: in XML that is not `rdf:about`, so ROBOT's file is wrong there. It is worth deciding whether to match the first and leave the second.

## Who is affected

Only someone who converts the RDFS (48 lines differ) or RDF (210 lines) vocabulary.

## How to reproduce

Save this as `in.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
rdfs: a owl:Ontology .
ex:p a owl:ObjectProperty ; rdfs:domain ex:A .
ex:A a owl:Class .
```

```
om convert -i in.ttl -o out.owl
robot convert -i in.ttl -o out.owl
```
