# RDF/XML and Turtle say a property is a data property where an import says it is an object property

Suggested priority: low

Found while fixing #801.

## What happens

An ontology uses a property as a data property without declaring it, and an ontology it imports has the same property as an object property. When owlmake writes the first ontology in RDF/XML or Turtle, it adds a type of its own:

```xml
<owl:DatatypeProperty rdf:about="http://example.org/p"/>
```

## What should happen

ROBOT 1.9.11 adds no type, because the ontology and its import together would then declare the property as two kinds. In functional syntax owlmake already leaves the declaration out.

## Who is affected

Ontologies that use an imported property as the wrong kind. No real one is known.

## The cause

The writer looks for such clashes among the ontology's own terms only (`illegal_punnings(&signature)` in `src/io/owlrdf.rs`). `missing_declarations` in `src/io/entities.rs`, which serves functional syntax, looks at the imports as well.

## How to reproduce

Save as `imported.ttl`:

```turtle
@prefix ex: <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
<http://example.org/imported> a owl:Ontology .
ex:p a owl:ObjectProperty .
```

as `catalog-v001.xml`:

```xml
<?xml version="1.0"?>
<catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
<uri name="http://example.org/imported" uri="imported.ttl"/>
</catalog>
```

and as `in.ofn`:

```
Prefix(ex:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/o>
Import(<http://example.org/imported>)
Declaration(Class(ex:A))
SubClassOf(ex:A DataMaxCardinality(1 ex:p))
)
```

```
om convert -i in.ofn -o out.owl
robot convert -i in.ofn -o out.owl
```
