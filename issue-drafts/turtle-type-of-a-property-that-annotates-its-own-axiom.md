# In Turtle, the type of a property that annotates its own axiom is written with the first types

Suggested priority: low

Found while fixing #757.

## What happens

Where a class and an annotation property have the same name, and an axiom of the class is annotated with that property, owlmake writes the property's type at the top of the block, before the class's own type. The meaning is the same.

## What should happen

ROBOT 1.9.11 writes `rdf:type owl:AnnotationProperty` after the block's other statements. RDF/XML already agrees with ROBOT here; only Turtle differs.

## Who is affected

Only an ontology that uses one name for an annotation property and for the thing whose axiom it annotates, and is written to Turtle.

## How to reproduce

Save this as `in.ofn`:

```
Prefix(ex:=<http://example.org/>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Ontology(<http://example.org/o>
SubClassOf(Annotation(ex:p "a") ex:p ex:D)
)
```

```
om convert -i in.ofn -o out.ttl
robot convert -i in.ofn -o out.ttl
```

ROBOT writes:

```
ex:p rdf:type owl:Class ;
     rdfs:subClassOf ex:D ;
     rdf:type owl:AnnotationProperty .
```

owlmake writes:

```
ex:p rdf:type owl:AnnotationProperty ,
              owl:Class ;
     rdfs:subClassOf ex:D .
```
